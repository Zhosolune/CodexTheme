//! 独占浏览器连接的 I/O 线程。队列满时要求重同步，不静默丢失应答或生命周期事件。
use super::*;
use std::{
    io::ErrorKind,
    net::Shutdown,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
};
use tungstenite::{
    Error, Message, WebSocket, client::client_with_config, protocol::WebSocketConfig,
};

const HANDSHAKE: Duration = Duration::from_secs(2);
const READ: Duration = Duration::from_millis(100);
const ACTIVE_READ: Duration = Duration::from_millis(2);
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
    socket
        .get_ref()
        .set_read_timeout(Some(READ))
        .map_err(|_| CONNECT)?;
    socket
        .get_ref()
        .set_write_timeout(Some(WRITE))
        .map_err(|_| CONNECT)?;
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
    stream: TcpStream,
    worker: Option<thread::JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
}

impl Transport {
    pub(super) fn connect(host: &Instance, installation: u16) -> Result<Self> {
        let socket = open(host, installation)?;
        let stream = socket.get_ref().try_clone().map_err(|_| CONNECT)?;
        let (urgent, high) = mpsc::sync_channel(16);
        let (normal, low) = mpsc::sync_channel(CAPACITY);
        let (tx, replies) = mpsc::sync_channel(CAPACITY);
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let worker = thread::Builder::new()
            .name("theme-cdp".into())
            .spawn(move || pump(socket, high, low, tx, stop))
            .map_err(|_| CONNECT)?;
        Ok(Self {
            urgent,
            normal,
            bytes: Arc::default(),
            replies,
            stream,
            worker: Some(worker),
            stopping,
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
            deadline,
            live,
            _quota,
        })
        .map_err(|e| match e {
            mpsc::TrySendError::Full(_) => BUSY.into(),
            mpsc::TrySendError::Disconnected(_) => CONNECT.into(),
        })
    }

    pub(super) fn receive(&self, timeout: Duration) -> Result<Option<Value>> {
        match self.replies.recv_timeout(timeout) {
            Ok(reply) => Ok(Some(reply.message)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(CONNECT.into()),
        }
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// 过滤无关日志和页面事件。每轮有界写入，再读一条，防止两个方向互相饿死。
fn pump(
    mut socket: WebSocket<TcpStream>,
    high: Receiver<Outgoing>,
    low: Receiver<Outgoing>,
    tx: SyncSender<Incoming>,
    stop: Arc<AtomicBool>,
) {
    let bytes = Arc::default();
    let mut idle = Instant::now();
    let mut ping = None::<Instant>;
    let mut read = READ;
    while !stop.load(Ordering::Acquire) {
        // 无窗口时也保留发现连接。只在持续无入站消息时探测半开连接。
        if ping.is_some_and(|t| t.elapsed() >= PONG) {
            return;
        }
        if ping.is_none() && idle.elapsed() >= IDLE {
            if socket.send(Message::Ping(Default::default())).is_err() {
                return;
            }
            ping = Some(Instant::now());
        }
        for _ in 0..8 {
            let Ok(item) = high.try_recv().or_else(|_| low.try_recv()) else {
                break;
            };
            if item.deadline <= Instant::now() || !item.live.load(Ordering::Acquire) {
                continue;
            }
            #[cfg(test)]
            let size = item.text.len();
            if socket.send(Message::text(item.text)).is_err() {
                return;
            }
            #[cfg(test)]
            crate::cdp::sample::SENT.fetch_add(size as u64, Ordering::Relaxed);
        }
        // 连续应答间尽快接收服务线程的下一条指令。静默后延长等待，入站消息仍立即唤醒。
        let timeout = if idle.elapsed() < Duration::from_millis(32) {
            ACTIVE_READ
        } else {
            READ
        };
        if timeout != read {
            if socket.get_ref().set_read_timeout(Some(timeout)).is_err() {
                return;
            }
            read = timeout;
        }
        match socket.read() {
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
                if tx.try_send(Incoming { message, _quota }).is_err() {
                    return;
                }
            }
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Ok(Message::Pong(_)) => {
                idle = Instant::now();
                ping = None;
            }
            Ok(Message::Ping(_)) => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
