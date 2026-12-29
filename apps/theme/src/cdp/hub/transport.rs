//! 独占浏览器连接的 I/O 线程。队列满时要求重同步，不静默丢失应答或生命周期事件。
use super::*;
use crate::wake::Notice;
use std::{
    io::ErrorKind,
    os::windows::io::{AsHandle, BorrowedHandle},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
};
use tungstenite::{
    Error, Message, WebSocket, client::client_with_config, protocol::WebSocketConfig,
};

mod events;
use events::{Connection, Signal};

const HANDSHAKE: Duration = Duration::from_secs(2);
const WRITE: Duration = Duration::from_secs(1);
const IDLE: Duration = Duration::from_secs(8);
const PONG: Duration = Duration::from_secs(4);
const MESSAGE: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const CAPACITY: usize = 64;
const BAD_VERSION: &str = "宿主未提供有效的本机浏览器调试端点。";

// 不使用 URL 规范化后的值。逐字匹配本轮端口和路径，拒绝转义与用户信息。
fn browser_id(body: &[u8], port: u16) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Version {
        #[serde(rename = "webSocketDebuggerUrl")]
        url: String,
    }
    let reply: Version = serde_json::from_slice(body).map_err(|_| BAD_VERSION)?;
    let prefix = format!("ws://127.0.0.1:{port}/devtools/browser/");
    let id = reply.url.strip_prefix(&prefix).ok_or(BAD_VERSION)?;
    if port == 0 || id.len() > 128 || !valid_id(&json!(id)) {
        return Err(BAD_VERSION.into());
    }
    Ok(id.to_owned())
}

// 进程退出或端口转移时拒绝沿用发现结果。
fn open(host: &Instance, installation: u16) -> Result<WebSocket<TcpStream>> {
    let verify = || -> Result<()> {
        if host.belongs_to(installation) && host.verified()? {
            Ok(())
        } else {
            Err(CONNECT.into())
        }
    };
    verify()?;
    let port = host.port;
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(HANDSHAKE))
        .build();
    let mut response = ureq::Agent::new_with_config(config)
        .get(format!("http://127.0.0.1:{port}/json/version"))
        .call()
        .map_err(|_| BAD_VERSION)?;
    if !response.status().is_success() {
        return Err(BAD_VERSION.into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_vec()
        .map_err(|_| BAD_VERSION)?;
    let id = browser_id(&bytes, port)?;
    verify()?;
    let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), HANDSHAKE)
        .map_err(|_| CONNECT)?;
    stream.set_nodelay(true).map_err(|_| CONNECT)?;
    stream
        .set_read_timeout(Some(HANDSHAKE))
        .map_err(|_| CONNECT)?;
    stream
        .set_write_timeout(Some(HANDSHAKE))
        .map_err(|_| CONNECT)?;
    let url = format!("ws://127.0.0.1:{port}/devtools/browser/{id}");
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MESSAGE))
        .max_frame_size(Some(MESSAGE))
        .write_buffer_size(0)
        .max_write_buffer_size(MESSAGE + 1024);
    let (socket, _) = client_with_config(url, stream, Some(limits)).map_err(|_| CONNECT)?;
    verify()?;
    #[cfg(test)]
    crate::cdp::sample::HUB.fetch_add(1, Ordering::Relaxed);
    Ok(socket)
}

// 队列条数由同步通道限制，字节额度随出队、失败或丢弃自动归还。
struct Quota {
    size: usize,
    total: Arc<AtomicUsize>,
}
impl Quota {
    fn reserve(total: &Arc<AtomicUsize>, size: usize) -> Result<Self> {
        if size > MESSAGE {
            return Err(BUSY.into());
        }
        let mut used = total.load(Ordering::Relaxed);
        loop {
            if used + size > MAX_BYTES {
                return Err(BUSY.into());
            }
            match total.compare_exchange_weak(
                used,
                used + size,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(current) => used = current,
            }
        }
        Ok(Self {
            size,
            total: total.clone(),
        })
    }
}
impl Drop for Quota {
    fn drop(&mut self) {
        self.total.fetch_sub(self.size, Ordering::Relaxed);
    }
}

struct Outgoing {
    text: String,
    following: Vec<(String, Arc<AtomicBool>)>,
    deadline: Instant,
    live: Arc<AtomicBool>,
    _quota: Quota,
}
struct Incoming {
    message: Value,
    _quota: Quota,
}

pub(super) struct Transport {
    urgent: SyncSender<Outgoing>,
    normal: SyncSender<Outgoing>,
    bytes: Arc<AtomicUsize>,
    replies: Receiver<Incoming>,
    ready: Notice,
    signal: Arc<Signal>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Transport {
    pub(super) fn connect(host: &Instance, installation: u16) -> Result<Self> {
        Self::start(open(host, installation)?)
    }

    // 只接收已完成握手的连接，测试可在同一入口使用独立回环对端。
    fn start(socket: WebSocket<TcpStream>) -> Result<Self> {
        let connection = Connection::new(socket)?;
        let signal = connection.signal.clone();
        let (urgent, high) = mpsc::sync_channel(16);
        let (normal, low) = mpsc::sync_channel(CAPACITY);
        let (tx, replies) = mpsc::sync_channel(CAPACITY);
        let ready = Notice::new()?;
        let incoming = ready.clone();
        let worker = thread::Builder::new()
            .name("theme-cdp".into())
            .spawn(move || pump(connection, high, low, tx, incoming))
            .map_err(|_| CONNECT)?;
        Ok(Self {
            urgent,
            normal,
            bytes: Arc::default(),
            replies,
            ready,
            signal,
            worker: Some(worker),
        })
    }

    pub(super) fn send(
        &self,
        text: String,
        urgent: bool,
        deadline: Instant,
        live: Arc<AtomicBool>,
    ) -> Result<()> {
        let _quota = Quota::reserve(&self.bytes, text.len())?;
        let tx = if urgent { &self.urgent } else { &self.normal };
        tx.try_send(Outgoing {
            text,
            following: Vec::new(),
            deadline,
            live,
            _quota,
        })
        .map_err(|e| match e {
            mpsc::TrySendError::Full(_) => BUSY,
            mpsc::TrySendError::Disconnected(_) => CONNECT,
        })?;
        self.signal.notify()
    }

    /// 整批共用一个队列槽和一次通知，逐帧保留独立的取消标记。
    pub(super) fn send_batch(
        &self,
        mut frames: Vec<(String, Arc<AtomicBool>)>,
        deadline: Instant,
    ) -> Result<()> {
        let bytes = frames.iter().map(|f| f.0.len()).sum::<usize>();
        if frames.is_empty() || frames.len() > 10 || bytes > 16 * 1024 {
            return Err(BUSY.into());
        }
        let (text, live) = frames.remove(0);
        let item = Outgoing {
            text,
            live,
            following: frames,
            deadline,
            _quota: Quota::reserve(&self.bytes, bytes)?,
        };
        self.urgent.try_send(item).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => BUSY,
            mpsc::TrySendError::Disconnected(_) => CONNECT,
        })?;
        self.signal.notify()
    }

    pub(super) fn receive(&self, timeout: Duration) -> Result<Option<Value>> {
        match self.replies.recv_timeout(timeout) {
            Ok(reply) => Ok(Some(reply.message)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(CONNECT.into()),
        }
    }

    /// 主循环同时等待收件和线程退出，断连时无需用伪消息占用队列。
    pub(super) fn handles(&self) -> [BorrowedHandle<'_>; 2] {
        [
            self.ready.as_handle(),
            self.worker.as_ref().unwrap().as_handle(),
        ]
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.signal.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// 过滤无关日志和页面事件。每轮有界写入，再读一条，防止两个方向互相饿死。
fn pump(
    mut io: Connection,
    high: Receiver<Outgoing>,
    low: Receiver<Outgoing>,
    tx: SyncSender<Incoming>,
    ready: Notice,
) {
    let bytes = Arc::default();
    let mut idle = Instant::now();
    let mut ping = None::<Instant>;
    while !io.signal.stopped() {
        // 无窗口时也保留发现连接。只在持续无入站消息时探测半开连接。
        if ping.is_some_and(|t| t.elapsed() >= PONG) {
            return;
        }
        if ping.is_none() && idle.elapsed() >= IDLE {
            if io.send(Message::Ping(Default::default())).is_err() {
                return;
            }
            ping = Some(Instant::now());
        }
        // 自动复位事件可能合并多次通知。用完本批预算时，读完一条就继续检查队列。
        let mut full_batch = true;
        for _ in 0..8 {
            let Ok(item) = high.try_recv().or_else(|_| low.try_recv()) else {
                full_batch = false;
                break;
            };
            if !item.following.is_empty() {
                // 仅在有界批次内暂存多个标准 WebSocket 帧，恢复原阈值后再读消息。
                let original = io.socket.get_config().write_buffer_size;
                io.socket.set_config(|c| c.write_buffer_size = 32 * 1024);
                #[cfg(test)]
                let mut bytes = 0;
                for (text, live) in std::iter::once((item.text, item.live)).chain(item.following) {
                    if item.deadline <= Instant::now() || !live.load(Ordering::Acquire) {
                        continue;
                    }
                    #[cfg(test)]
                    {
                        bytes += text.len();
                    }
                    if io.socket.write(Message::text(text)).is_err() {
                        return;
                    }
                }
                if io.flush().is_err() {
                    return;
                }
                io.socket.set_config(|c| c.write_buffer_size = original);
                #[cfg(test)]
                crate::cdp::sample::SENT.fetch_add(bytes as u64, Ordering::Relaxed);
                continue;
            }
            if item.deadline <= Instant::now() || !item.live.load(Ordering::Acquire) {
                continue;
            }
            #[cfg(test)]
            let size = item.text.len();
            if io.send(Message::text(item.text)).is_err() {
                return;
            }
            #[cfg(test)]
            crate::cdp::sample::SENT.fetch_add(size as u64, Ordering::Relaxed);
        }
        // 先读尽 WebSocket 已缓存的消息，只有真正缺少数据时才等待网络通知。
        match io.socket.read() {
            Ok(Message::Text(text)) => {
                #[cfg(test)]
                crate::cdp::sample::RECEIVED.fetch_add(text.len() as u64, Ordering::Relaxed);
                idle = Instant::now();
                let Ok(message) = serde_json::from_str::<Value>(&text) else {
                    return;
                };
                if message.get("id").is_none()
                    && !matches!(
                        message["method"].as_str(),
                        Some(
                            "Target.targetCreated"
                                | "Target.targetDestroyed"
                                | "Target.targetCrashed"
                                | "Target.targetInfoChanged"
                                | "Target.detachedFromTarget"
                                | "Page.frameNavigated"
                                | "Runtime.executionContextsCleared"
                                | "Runtime.executionContextCreated"
                                | "Runtime.executionContextDestroyed"
                                | "Runtime.bindingCalled"
                        )
                    )
                {
                    continue;
                }
                let Ok(_quota) = Quota::reserve(&bytes, text.len()) else {
                    return;
                };
                if tx.try_send(Incoming { message, _quota }).is_err() || !ready.notify() {
                    return;
                }
            }
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                let deadline = ping.map_or(idle + IDLE, |sent| sent + PONG);
                if !full_batch && io.wait(deadline).is_err() {
                    return;
                }
            }
            Ok(Message::Pong(_)) => {
                idle = Instant::now();
                ping = None;
            }
            // tungstenite 已经排入 Pong，确保写阻塞时也遵守同一写入期限。
            Ok(Message::Ping(_)) if io.flush().is_ok() => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use tungstenite::protocol::Role;

    // 不涉及浏览器发现。对端读取设上限，遗漏通知时测试及时失败。
    fn pair() -> (WebSocket<TcpStream>, WebSocket<TcpStream>) {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let client = TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let peer = server.accept().unwrap().0;
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        (
            WebSocket::from_raw_socket(client, Role::Client, None),
            WebSocket::from_raw_socket(peer, Role::Server, None),
        )
    }

    #[test]
    fn trial_frames_cancel_independently_and_flush_before_single_send() {
        let (socket, mut peer) = pair();
        let wire = Transport::start(socket).unwrap();
        let frame = |n: usize, live| (n.to_string(), Arc::new(AtomicBool::new(live)));
        let end = Instant::now() + Duration::from_secs(3);
        // 首项已取消仍须检查后续帧，整批已过期则全部跳过。
        wire.send_batch(vec![frame(0, true), frame(1, true)], Instant::now())
            .unwrap();
        let batch = (2..12).map(|i| frame(i, i % 2 != 0)).collect();
        wire.send_batch(batch, end).unwrap();
        for n in [3, 5, 7, 9, 11] {
            assert_eq!(peer.read().unwrap(), Message::text(n.to_string()));
        }
        wire.send("tail".into(), true, end, Arc::new(AtomicBool::new(true)))
            .unwrap();
        assert_eq!(peer.read().unwrap(), Message::text("tail"));
    }

    #[test]
    fn silent_socket_wakes_for_queue_ping_and_drop() {
        let (socket, mut peer) = pair();
        let wire = Transport::start(socket).unwrap();
        let live = Arc::new(AtomicBool::new(true));
        let end = Instant::now() + Duration::from_secs(3);
        // 对端不主动发数据，发送端必须独立唤醒。连续入队跨过多个发送批次。
        for urgent in [false, true] {
            thread::sleep(Duration::from_millis(50));
            for n in 0..16 {
                wire.send(n.to_string(), urgent, end, live.clone()).unwrap();
            }
            for n in 0..16 {
                assert_eq!(peer.read().unwrap(), Message::text(n.to_string()));
            }
        }
        peer.send(Message::Ping(vec![7].into())).unwrap();
        assert_eq!(peer.read().unwrap(), Message::Pong(vec![7].into()));
        assert_eq!(wire.bytes.load(Ordering::Relaxed), 0);
        let start = Instant::now();
        drop(wire);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn one_notification_drains_multiple_batches_and_skips_stale_items() {
        let (socket, mut peer) = pair();
        let io = Connection::new(socket).unwrap();
        let signal = io.signal.clone();
        let (_urgent, high) = mpsc::sync_channel(16);
        let (normal, low) = mpsc::sync_channel(CAPACITY);
        let (tx, _rx) = mpsc::sync_channel(CAPACITY);
        let bytes = Arc::default();
        for n in 0..35 {
            normal
                .try_send(Outgoing {
                    text: n.to_string(),
                    following: Vec::new(),
                    deadline: Instant::now() + if n == 0 { Duration::ZERO } else { IDLE },
                    live: Arc::new(AtomicBool::new(n != 1)),
                    _quota: Quota::reserve(&bytes, 2).unwrap(),
                })
                .unwrap();
        }
        signal.notify().unwrap();
        let worker = thread::spawn(move || pump(io, high, low, tx, Notice::new().unwrap()));
        for n in 2..35 {
            assert_eq!(peer.read().unwrap(), Message::text(n.to_string()));
        }
        signal.stop();
        worker.join().unwrap();
        assert_eq!(bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn backpressure_preserves_frame_and_following_message() {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{SO_SNDBUF, SOL_SOCKET, setsockopt};
        let (socket, mut peer) = pair();
        let size = 4096i32.to_ne_bytes();
        // SAFETY: 只缩小测试连接的发送缓冲区，指针和长度来自同一数组。
        assert_eq!(
            unsafe {
                setsockopt(
                    socket.get_ref().as_raw_socket() as usize,
                    SOL_SOCKET,
                    SO_SNDBUF,
                    size.as_ptr(),
                    size.len() as i32,
                )
            },
            0
        );
        let mut io = Connection::new(socket).unwrap();
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            assert_eq!(
                peer.read().unwrap(),
                Message::Binary(vec![42; MESSAGE].into())
            );
            assert_eq!(peer.read().unwrap(), Message::text("end"));
        });
        io.send(Message::Binary(vec![42; MESSAGE].into())).unwrap();
        io.send(Message::text("end")).unwrap();
        reader.join().unwrap();
    }

    #[test]
    fn exact_version_endpoint_only() {
        let addr = "ws://127.0.0.1:9832/devtools/browser/";
        let parse = |url: &str| {
            browser_id(
                &serde_json::to_vec(&json!({"webSocketDebuggerUrl":url})).unwrap(),
                9832,
            )
        };
        assert_eq!(parse(&format!("{addr}A-1_x")).unwrap(), "A-1_x");
        for suffix in ["", "a/b", "%61", "..", "a?x", "a#b", "汉", "a\\b"] {
            assert!(parse(&format!("{addr}{suffix}")).is_err());
        }
        for invalid in [
            "localhost:9832",
            "127.0.0.1:09832",
            "user@127.0.0.1:9832",
            "127.0.0.1:9833",
            "[::1]:9832",
        ] {
            assert!(parse(&format!("ws://{invalid}/devtools/browser/a")).is_err());
        }
    }

    #[test]
    fn limits_and_releases_bytes() {
        let n = Arc::default();
        let first = Quota::reserve(&n, MESSAGE).unwrap();
        let _second = Quota::reserve(&n, MESSAGE).unwrap();
        assert!(Quota::reserve(&n, 1).is_err());
        drop(first);
        assert!(Quota::reserve(&n, MESSAGE).is_ok());
        assert!(Quota::reserve(&n, MESSAGE + 1).is_err());
    }
}
