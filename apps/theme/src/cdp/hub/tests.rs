//! 只监听测试进程自己的 IPv4 回环随机端口，不接触安装环境。
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process,
    sync::mpsc,
};
use tungstenite::{Message, WebSocket};

const FIXTURE: &str = "file:///isolated/test.html?target=main";
const WAIT: Duration = Duration::from_secs(3);

#[test]
#[ignore = "真实回环连接按正式心跳阈值等待，约 12 秒"]
fn silent_peer_timeout() {
    let (finish, stop) = mpsc::channel();
    let (mut hub, worker) = connect(move |peer| {
        // 保持 TCP 打开。直接读取客户端帧头，避免服务端 WebSocket 自动回复 Pong。
        use std::io::Read;
        let stream = peer.socket.get_mut();
        stream
            .set_read_timeout(Some(Duration::from_secs(16)))
            .unwrap();
        let mut frame = [0; 6];
        stream.read_exact(&mut frame).unwrap();
        assert_eq!(frame[..2], [0x89, 0x80]);
        stop.recv_timeout(Duration::from_secs(12)).unwrap();
    });
    let start = Instant::now();
    assert!(hub.next(Duration::from_secs(18)).is_err());
    let elapsed = start.elapsed();
    finish.send(()).unwrap();
    worker.join().unwrap();
    assert!((Duration::from_secs(11)..Duration::from_secs(17)).contains(&elapsed));
    eprintln!("对端保持连接且不回 Pong，失联检测耗时 {elapsed:?}");
    drop(hub);
    let (mut next, worker) = connect(|peer| {
        peer.created("new", "page", FIXTURE);
        peer.attach("new", "s");
    });
    assert_eq!(attached(&mut next).target, "new");
    worker.join().unwrap();
}

#[test]
fn reconnect_rediscovery_and_backoff() {
    let mut link = Link::default();
    let mut generation = None;
    for _ in 0..2 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let worker = thread::spawn(move || {
            let mut peer = Peer::accept(listener);
            let discovery = peer.read("Target.setDiscoverTargets");
            peer.send(json!({"id":discovery["id"],"result":{}}));
            peer.created("same", "page", FIXTURE);
            peer.attach("same", "s");
        });
        let event = link
            .poll(
                || Instance::attach(process::id(), port),
                port,
                Some(FIXTURE.into()),
                WAIT,
            )
            .unwrap();
        let Some(Event::Attached(page)) = event else {
            panic!("重新发现失败")
        };
        assert_ne!(Some(page.connection), generation);
        generation = Some(page.connection);
        worker.join().unwrap();
        assert!(
            link.poll(|| panic!("已有连接不应重复发现"), port, None, WAIT)
                .is_err()
        );
        assert!(link.active.is_none());
        assert!(
            link.poll(|| panic!("退避期间不应重新发现"), port, None, WAIT)
                .unwrap()
                .is_none()
        );
        link.retry = None;
    }
}

struct Peer {
    socket: WebSocket<TcpStream>,
    _listener: TcpListener,
}
impl Peer {
    // 保留监听套接字直至测试结束，确保建连前后的进程核验均使用真实监听表。
    fn accept(listener: TcpListener) -> Self {
        let port = listener.local_addr().unwrap().port();
        let mut http = listener.accept().unwrap().0;
        http.set_read_timeout(Some(WAIT)).unwrap();
        let mut lines = BufReader::new(&http).lines().map(|s| s.unwrap());
        assert_eq!(lines.next().unwrap(), "GET /json/version HTTP/1.1");
        for line in lines {
            if line.is_empty() {
                break;
            }
        }
        let body=json!({"webSocketDebuggerUrl":format!("ws://127.0.0.1:{port}/devtools/browser/mock-1")}).to_string();
        write!(
            http,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
        drop(http);
        let sock = listener.accept().unwrap().0;
        sock.set_read_timeout(Some(WAIT)).unwrap();
        sock.set_write_timeout(Some(WAIT)).unwrap();
        sock.set_nodelay(true).unwrap();
        Self {
            socket: tungstenite::accept(sock).unwrap(),
            _listener: listener,
        }
    }

    fn read(&mut self, method: &str) -> Value {
        let msg = self.socket.read().unwrap();
        let value: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(value["method"], method);
        value
    }

    fn send(&mut self, value: Value) {
        self.socket.send(Message::text(value.to_string())).unwrap();
    }

    fn created(&mut self, id: &str, kind: &str, url: &str) {
        self.send(json!({"method":"Target.targetCreated","params":{"targetInfo":{"targetId":id,"type":kind,"url":url}}}));
    }

    fn attach(&mut self, id: &str, session: &str) {
        let call = self.read("Target.attachToTarget");
        assert_eq!(call["params"], json!({"targetId":id,"flatten":true}));
        self.send(json!({"id":call["id"],"result":{"sessionId":session}}));
    }
}

fn connect(script: impl FnOnce(&mut Peer) + Send + 'static) -> (Hub, thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = thread::spawn(move || {
        let mut peer = Peer::accept(listener);
        let discovery = peer.read("Target.setDiscoverTargets");
        assert_eq!(discovery["params"], json!({"discover":true}));
        peer.send(json!({"id":discovery["id"],"result":{}}));
        script(&mut peer)
    });
    let hub = Hub::connect(
        || Instance::attach(process::id(), port),
        port,
        Some(FIXTURE.into()),
    )
    .unwrap();
    (hub, worker)
}

fn attached(hub: &mut Hub) -> Page {
    let Some(Event::Attached(page)) = hub.next(WAIT).unwrap() else {
        panic!("未收到附加事件")
    };
    page
}

#[test]
fn service_wait_drains_coalesced_input_and_detects_disconnect() {
    let (tx, rx) = mpsc::channel();
    let (mut hub, worker) = connect(move |peer| {
        peer.created("ok", "page", FIXTURE);
        peer.attach("ok", "session");
        rx.recv_timeout(WAIT).unwrap();
    });
    let end = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < end);
        if let Some(Event::Attached(_)) = hub
            .poll(
                end.saturating_duration_since(Instant::now()),
                |handles, timeout| crate::wake::wait(&handles, timeout),
            )
            .unwrap()
        {
            break;
        }
    }
    tx.send(()).unwrap();
    let start = Instant::now();
    while hub
        .poll(WAIT, |handles, timeout| {
            crate::wake::wait(&handles, timeout)
        })
        .is_ok()
    {
        assert!(start.elapsed() < WAIT);
    }
    assert!(start.elapsed() < WAIT);
    worker.join().unwrap();
}

#[test]
fn discovery_filters_targets_and_matches_responses() {
    let (mut hub, server) = connect(|peer| {
        peer.created("0", "page", "about:blank");
        peer.created("x", "page", "file:///isolated/test.html");
        peer.created("x", "worker", FIXTURE);
        peer.created("x", "page", "app://-/index.html");
        peer.created("x/a", "page", FIXTURE);
        peer.send(json!({"method":"Target.targetInfoChanged","params":{"targetInfo":{"targetId":"0","url":FIXTURE,"type":"page"}}}));
        peer.created("0", "page", FIXTURE);
        peer.created("1", "page", FIXTURE);
        peer.attach("0", "a");
        peer.attach("1", "b");
        let first = peer.read("Page.enable");
        let second = peer.read("Runtime.enable");
        assert_eq!(first["sessionId"], "a");
        assert_eq!(second["sessionId"], "b");
        peer.send(json!({"sessionId":"a","id":second["id"],"result":{"bad":true}}));
        peer.send(json!({"sessionId":"b","id":second["id"],"result":{"ok":true}}));
        peer.send(json!({"sessionId":"a","id":first["id"],"result":{"exceptionDetails":{}}}));
        peer.send(json!({"method":"Runtime.consoleAPICalled","sessionId":"a","params":{}}));
        peer.send(json!({"method":"Runtime.executionContextCreated","sessionId":"a","params":{"context":{"id":22}}}));
        peer.send(json!({"method":"Target.targetInfoChanged","params":{"targetInfo":{"targetId":"0","url":"about:blank","type":"page"}}}));
        let detach = peer.read("Target.detachFromTarget");
        assert_eq!(detach["params"]["sessionId"], "a");
        peer.send(json!({"id":detach["id"],"result":{}}));
        peer.send(json!({"method":"Target.targetDestroyed","params":{"targetId":"1"}}));
    });
    let a = attached(&mut hub);
    let b = attached(&mut hub);
    let first = hub.request(&a, "Page.enable", json!({}), false).unwrap();
    let second = hub.request(&b, "Runtime.enable", json!({}), false).unwrap();
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,id,Ok(value))) if page==b&&id==second&&value["ok"]==true)
    );
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,id,Err(e))) if page==a&&id==first&&e==REJECTED)
    );
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Notice(page,name,p)) if page==a&&name=="Runtime.executionContextCreated"&&p["context"]["id"]==22)
    );
    for expected in [a, b] {
        assert!(matches!(hub.next(WAIT).unwrap(),Some(Event::Removed(page)) if page==expected));
        assert_eq!(
            hub.request(&expected, "Page.enable", json!({}), true)
                .unwrap_err(),
            STALE
        );
    }
    server.join().unwrap();
    assert!(hub.next(WAIT).is_err());
}

#[test]
fn stale_navigation_timeout_and_new_connection() {
    let (mut hub, server) = connect(|peer| {
        peer.created("same", "page", FIXTURE);
        peer.attach("same", "s");
        let call = peer.read("Runtime.evaluate");
        peer.send(json!({"method":"Page.frameNavigated","sessionId":"s","params":{"frame":{"parentId":"main","url":"about:blank"}}}));
        peer.send(json!({"method":"Page.frameNavigated","sessionId":"s","params":{"frame":{"url":FIXTURE}}}));
        peer.send(json!({"sessionId":"s","id":call["id"],"result":{}}));
        let late = peer.read("Page.enable");
        let ok = peer.read("Runtime.enable");
        peer.send(json!({"sessionId":"s","id":late["id"],"result":{}}));
        peer.send(json!({"sessionId":"s","id":ok["id"],"error":{"code":-1}}));
        peer.send(json!({"method":"Target.detachedFromTarget","params":{"sessionId":"s"}}));
        peer.send(json!({"method":"Runtime.bindingCalled","sessionId":"s","params":{}}));
    });
    let old = attached(&mut hub);
    hub.request(&old, "Runtime.evaluate", json!({}), false)
        .unwrap();
    let Some(Event::Navigated(previous, new)) = hub.next(WAIT).unwrap() else {
        panic!("未更新文档")
    };
    assert_eq!(previous, old);
    assert_ne!(old, new);
    assert_eq!(
        hub.request(&old, "Page.enable", json!({}), false)
            .unwrap_err(),
        STALE
    );
    let late = hub
        .queue(
            Action::Request(new.clone()),
            "Page.enable",
            json!({}),
            true,
            Duration::from_millis(300),
        )
        .unwrap();
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(_,id,Err(e))) if id==late&&e==TIMEOUT)
    );
    let ok = hub
        .request(&new, "Runtime.enable", json!({}), true)
        .unwrap();
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(_,id,Err(e))) if id==ok&&e==REJECTED)
    );
    assert!(matches!(hub.next(WAIT).unwrap(),Some(Event::Removed(page)) if page==new));
    server.join().unwrap();
    assert!(hub.next(WAIT).is_err());
    drop(hub);
    let (mut hub, server) = connect(|peer| {
        peer.created("same", "page", FIXTURE);
        peer.attach("same", "s");
    });
    let fresh = attached(&mut hub);
    assert_ne!(old.connection, fresh.connection);
    assert_eq!(
        hub.request(&old, "Runtime.enable", json!({}), false)
            .unwrap_err(),
        STALE
    );
    server.join().unwrap();
}

#[test]
fn trial_batch_matches_reversed_replies_and_cancels_gaps() {
    let (mut hub, server) = connect(|peer| {
        peer.created("0", "page", FIXTURE);
        peer.created("1", "page", FIXTURE);
        peer.attach("0", "a");
        peer.attach("1", "b");
        // 收齐四帧后才发首个应答。刻意混入错会话、重复应答和逾期应答。
        let frames: Vec<_> = (0..4).map(|_| peer.read("Runtime.evaluate")).collect();
        for (i, f) in frames.iter().enumerate() {
            assert_eq!(f["params"]["uniqueContextId"], i.to_string());
            assert_eq!(f["sessionId"], if i < 2 { "a" } else { "b" });
        }
        peer.send(json!({"id":frames[0]["id"],"sessionId":"b","result":{}}));
        for i in [3, 3, 2, 0] {
            let f = &frames[i];
            peer.send(json!({"id":f["id"],"sessionId":f["sessionId"],"result":{"slot":i}}));
        }
        let next = peer.read("Runtime.enable");
        peer.send(json!({"id":frames[1]["id"],"sessionId":"a","result":{}}));
        peer.send(json!({"id":next["id"],"sessionId":"b","result":{}}));
    });
    let a = attached(&mut hub);
    let b = attached(&mut hub);
    let calls = (0..4)
        .map(|i| {
            (
                if i < 2 { a.clone() } else { b.clone() },
                json!({"uniqueContextId":i.to_string()}),
            )
        })
        .collect();
    let deadline = Instant::now() + Duration::from_millis(800);
    let ids = hub.trial_submit(calls, deadline).unwrap();
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|id| hub.pending[id].deadline == deadline));
    for i in [3, 2, 0] {
        assert!(
            matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,id,Ok(v)))
            if id==ids[i] && v["slot"]==i && page==if i<2{a.clone()}else{b.clone()})
        );
    }
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,id,Err(e))) if page==a && id==ids[1] && e==TIMEOUT)
    );
    assert!(hub.pending.is_empty());
    let id = hub.request(&b, "Runtime.enable", json!({}), true).unwrap();
    assert!(
        matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,n,Ok(_))) if page==b && id==n)
    );
    server.join().unwrap();
}

#[test]
fn trial_batch_disconnect_rejects_previous_connection_and_oversized_groups() {
    let (mut hub, server) = connect(|peer| {
        peer.created("same", "page", FIXTURE);
        peer.attach("same", "s");
        let a = peer.read("Runtime.evaluate");
        peer.read("Runtime.evaluate");
        peer.send(json!({"id":a["id"],"sessionId":"s","result":{}}));
        // 只交付第一侧，立即断开。后续连接复用页面与会话标识。
    });
    let old = attached(&mut hub);
    let ids = hub
        .trial_submit(vec![(old.clone(), json!({})); 2], Instant::now() + WAIT)
        .unwrap();
    assert!(matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(_,id,Ok(_))) if id==ids[0]));
    server.join().unwrap();
    assert!(hub.next(WAIT).is_err());
    drop(hub);
    let (mut hub, server) = connect(|peer| {
        peer.created("same", "page", FIXTURE);
        peer.attach("same", "s");
        for _ in 0..2 {
            let call = peer.read("Runtime.evaluate");
            assert_eq!(call["params"]["uniqueContextId"], "fresh");
            peer.send(json!({"id":call["id"],"sessionId":"s","result":{}}));
        }
    });
    let new = attached(&mut hub);
    let good = (new.clone(), json!({"uniqueContextId":"fresh"}));
    for invalid in [
        vec![good.clone(), (old, json!({}))],
        vec![good.clone(); 11],
        vec![(new.clone(), json!({"expression":"x".repeat(16384)}))],
    ] {
        assert!(hub.trial_submit(invalid, Instant::now() + WAIT).is_err());
        assert!(hub.pending.is_empty());
    }
    for expected in hub
        .trial_submit(vec![good; 2], Instant::now() + WAIT)
        .unwrap()
    {
        assert!(
            matches!(hub.next(WAIT).unwrap(),Some(Event::Answer(page,id,Ok(_))) if page==new && id==expected)
        );
    }
    server.join().unwrap();
}

#[test]
fn cancelled_attach_is_detached_and_pressure_is_explicit() {
    let (tx, rx) = mpsc::channel();
    let (mut hub, server) = connect(move |peer| {
        peer.created("gone", "page", FIXTURE);
        peer.send(json!({"method":"Target.targetCrashed","params":{"targetId":"gone"}}));
        peer.attach("gone", "gone-session");
        let cleanup = peer.read("Target.detachFromTarget");
        assert_eq!(cleanup["params"]["sessionId"], "gone-session");
        peer.send(json!({"id":cleanup["id"],"result":{}}));
        peer.created("ok", "page", FIXTURE);
        peer.attach("ok", "session");
        rx.recv_timeout(WAIT).unwrap();
    });
    let p = attached(&mut hub);
    assert_eq!(p.target, "ok");
    let mut count = 0;
    loop {
        match hub.request(&p, "Runtime.enable", json!({}), false) {
            Ok(_) => count += 1,
            Err(e) => {
                assert_eq!(e, BUSY);
                break;
            }
        }
    }
    assert!((1..=LIMIT - 16).contains(&count));
    assert!(hub.request(&p, "Page.enable", json!({}), true).is_ok());
    tx.send(()).unwrap();
    server.join().unwrap();
}
