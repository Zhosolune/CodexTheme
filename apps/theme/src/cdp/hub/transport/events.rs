//! 单条非阻塞连接的网络事件、发送通知与停止通知。
use super::*;
use std::os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    Networking::WinSock::{
        FD_CLOSE, FD_READ, FD_WRITE, WSAEnumNetworkEvents, WSAEventSelect, WSANETWORKEVENTS,
    },
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects},
};

// 网络事件由 Winsock 原子读取并复位，队列通知由等待者自动消费。
fn event(manual: bool) -> Result<OwnedHandle> {
    // SAFETY: 创建未命名、不可继承的事件，成功后交给唯一所有者关闭。
    unsafe {
        let handle = CreateEventW(std::ptr::null(), manual.into(), 0, std::ptr::null());
        if handle.is_null() {
            return Err(CONNECT.into());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

/// 队列保存实际任务，事件只提示接收方重新检查队列与退出标志。
pub(super) struct Signal {
    wake: OwnedHandle,
    stop: AtomicBool,
}

impl Signal {
    /// 入队成功后通知，即使线程尚未进入等待，事件也保持有效。
    pub(super) fn notify(&self) -> Result<()> {
        // SAFETY: 调用期间持有事件所有者的引用。
        if unsafe { SetEvent(self.wake.as_raw_handle()) } == 0 {
            return Err(CONNECT.into());
        }
        Ok(())
    }

    /// 同时打断常规等待和写缓冲区等待。
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.notify();
    }

    /// 退出状态独立于可合并、可自动复位的通知。
    pub(super) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// 字段按声明顺序销毁，先关闭套接字，再释放关联的网络事件。
pub(super) struct Connection {
    pub(super) socket: WebSocket<TcpStream>,
    network: OwnedHandle,
    pub(super) signal: Arc<Signal>,
}

impl Connection {
    /// 握手完成后注册网络事件，WSAEventSelect 同时切换到非阻塞模式。
    pub(super) fn new(socket: WebSocket<TcpStream>) -> Result<Self> {
        let io = Self {
            socket,
            network: event(true)?,
            signal: Arc::new(Signal {
                wake: event(false)?,
                stop: AtomicBool::new(false),
            }),
        };
        // SAFETY: 两个句柄都由 io 持有，套接字不再复制或切换回阻塞模式。
        let result = unsafe {
            WSAEventSelect(
                io.socket.get_ref().as_raw_socket() as usize,
                io.network.as_raw_handle() as isize,
                (FD_READ | FD_WRITE | FD_CLOSE) as i32,
            )
        };
        if result != 0 {
            return Err(CONNECT.into());
        }
        Ok(io)
    }

    /// 等待到网络变化、队列通知或最近期限，返回后由调用方重查状态。
    pub(super) fn wait(&self, deadline: Instant) -> Result<()> {
        let handles = [
            self.signal.wake.as_raw_handle(),
            self.network.as_raw_handle(),
        ];
        let remaining = deadline.saturating_duration_since(Instant::now());
        // 期限只来自写超时或心跳，向上取整避免最后不足一毫秒反复空转。
        let ms = remaining.as_nanos().div_ceil(1_000_000) as u32;
        // SAFETY: 等待期间两个事件保持存活，数组长度与传给系统的数量一致。
        match unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, ms) } {
            WAIT_OBJECT_0 | WAIT_TIMEOUT => Ok(()),
            n if n == WAIT_OBJECT_0 + 1 => {
                let mut events = WSANETWORKEVENTS::default();
                // SAFETY: 使用注册时的同一对句柄原子清除通知。关闭时先读尽尾帧。
                let result = unsafe {
                    WSAEnumNetworkEvents(
                        self.socket.get_ref().as_raw_socket() as usize,
                        self.network.as_raw_handle() as isize,
                        &mut events,
                    )
                };
                if result != 0 {
                    return Err(CONNECT.into());
                }
                Ok(())
            }
            _ => Err(CONNECT.into()),
        }
    }

    /// 写阻塞时帧已在 tungstenite 内部排队，禁止重发原消息。
    pub(super) fn send(&mut self, message: Message) -> Result<()> {
        let result = self.socket.send(message);
        self.finish(result)
    }

    /// 冲刷自动产生的控制帧。
    pub(super) fn flush(&mut self) -> Result<()> {
        let result = self.socket.flush();
        self.finish(result)
    }

    // 队列通知可能在写阻塞期间到达，恢复写入后由当前批次或下一批继续处理。
    fn finish(&mut self, mut result: tungstenite::Result<()>) -> Result<()> {
        let end = Instant::now() + WRITE;
        loop {
            match result {
                Ok(()) => return Ok(()),
                Err(Error::Io(ref e)) if e.kind() == ErrorKind::WouldBlock => {
                    if self.signal.stopped() || Instant::now() >= end {
                        return Err(CONNECT.into());
                    }
                    self.wait(end)?;
                    result = self.socket.flush();
                }
                _ => return Err(CONNECT.into()),
            }
        }
    }
}
