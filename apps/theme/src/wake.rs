//! 服务主循环的 Windows 等待对象。只传递唤醒提示，状态以文件、队列和任务结果为准。
use crate::Result;
use std::{
    os::windows::{
        ffi::OsStrExt,
        io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    sync::Arc,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification,
        FindFirstChangeNotificationW, FindNextChangeNotification,
    },
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
};

/// 队列可以合并唤醒。等待前必须先检查是否还有未消费的消息。
#[derive(Clone)]
pub(crate) struct Notice(Arc<OwnedHandle>);

impl Notice {
    /// 创建匿名自动复位事件。
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: 无名称、不继承，成功后由 OwnedHandle 唯一负责关闭。
        unsafe {
            let handle = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
            if handle.is_null() {
                return Err("无法创建服务通知事件。".into());
            }
            Ok(Self(Arc::new(OwnedHandle::from_raw_handle(handle))))
        }
    }

    /// 先成功入队，再通知主循环。
    pub(crate) fn notify(&self) -> bool {
        // SAFETY: 共享所有者在调用期间保持事件有效。
        unsafe { SetEvent(self.0.as_raw_handle()) != 0 }
    }
}

impl AsHandle for Notice {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

/// 只监视 resident 顶层的标记增删、原子替换和维护结果写入。
pub(crate) struct Directory(HANDLE);

impl Directory {
    /// 文件系统不支持通知时由调度器限时复查。
    pub(crate) fn open(dir: &Path) -> Option<Self> {
        let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: 路径以 NUL 结束，返回的通知句柄用专用 API 关闭。
        let handle = unsafe {
            FindFirstChangeNotificationW(
                path.as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )
        };
        (handle != INVALID_HANDLE_VALUE).then(|| Self(handle))
    }

    /// 在重新读取磁盘状态前重新布防，读取期间的新变化将触发下一轮。
    pub(crate) fn rearm(&self) -> bool {
        // SAFETY: 仅服务线程对有效通知句柄操作。
        unsafe { FindNextChangeNotification(self.0) != 0 }
    }
}

impl AsHandle for Directory {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        // SAFETY: 借用不超过 Directory 的生存期。
        unsafe { BorrowedHandle::borrow_raw(self.0) }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: 此处唯一关闭成功创建的目录通知。
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

/// 检查目录、进程或线程这类不会因读取而复位的对象，持续收件时也处理本地变化。
pub(crate) fn signaled(handle: BorrowedHandle<'_>) -> bool {
    // SAFETY: 调用期间句柄保持有效，等待失败也交给业务层复核。
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) != WAIT_TIMEOUT }
}

/// 等待任一信号或业务期限，不在等待层消耗队列数据。
pub(crate) fn wait(handles: &[BorrowedHandle<'_>], timeout: Duration) -> Result<()> {
    if handles.is_empty() {
        std::thread::sleep(timeout);
        return Ok(());
    }
    let raw: Vec<_> = handles.iter().map(AsRawHandle::as_raw_handle).collect();
    let ms = timeout
        .as_nanos()
        .div_ceil(1_000_000)
        .min(u128::from(u32::MAX - 1)) as u32;
    // SAFETY: 调用期间所有句柄均被借用，实际只等待一组固定数量的服务对象。
    let result = unsafe { WaitForMultipleObjects(raw.len() as u32, raw.as_ptr(), 0, ms) };
    if result != WAIT_TIMEOUT && result >= raw.len() as u32 {
        return Err("等待服务通知失败。".into());
    }
    #[cfg(test)]
    {
        use crate::cdp::sample::{LOCAL_SIGNALS, LOCAL_TIMEOUTS};
        let counter = if result == WAIT_TIMEOUT {
            &LOCAL_TIMEOUTS
        } else {
            &LOCAL_SIGNALS
        };
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};

    #[test]
    fn directory_rearms_for_atomic_replace_and_stop() {
        let dir = tempfile::tempdir().unwrap();
        let enabled = dir.path().join("enabled");
        fs::write(&enabled, "1").unwrap();
        let notice = Directory::open(dir.path()).unwrap();
        let other = Notice::new().unwrap();
        for i in 0..3 {
            if i == 2 {
                fs::remove_file(&enabled).unwrap();
            } else {
                crate::storage::atomic_write(&dir.path().join("safe-mode"), &[i]).unwrap();
            }
            let start = Instant::now();
            wait(
                &[notice.as_handle(), other.as_handle()],
                Duration::from_secs(2),
            )
            .unwrap();
            assert!(start.elapsed() < Duration::from_secs(1));
            assert!(signaled(notice.as_handle()));
            assert!(notice.rearm());
        }
    }
}
