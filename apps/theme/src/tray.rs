//! 轻量托盘仅处理入口和菜单。管理窗口按需独立启动，关闭窗口不影响服务。
use codex_theme::deployment::{CLI, MANAGER, Mode};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr,
    sync::mpsc,
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const EVENT: u32 = WM_APP + 31;
const CLASS: *const u16 = w!("CodexTheme.Tray.1");
pub(crate) struct Tray {
    window: isize,
    worker: Option<thread::JoinHandle<()>>,
}

impl Tray {
    /// 托盘故障不阻止主题加载。消息循环单独运行，菜单不占用冷启动监听线程。
    pub fn start(root: &Path) -> Option<Self> {
        if Mode::read(root).ok().flatten() != Some(Mode::Full) || !root.join(MANAGER).is_file() {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("theme-tray".into())
            .spawn(move || run(tx))
            .ok()?;
        let window = rx.recv().ok()?;
        Some(Self {
            window,
            worker: Some(worker),
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: 只通知本进程持有的托盘线程，弹出菜单时先结束菜单。
        unsafe {
            PostMessageW(self.window as HWND, WM_CANCELMODE, 0, 0);
            PostMessageW(self.window as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn icon(hwnd: HWND, action: u32) {
    if cfg!(test) {
        return;
    }
    // SAFETY: 窗口及共享图标均由本线程创建，Shell 复制结构体内容。
    unsafe {
        let mut item = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: EVENT,
            hIcon: LoadIconW(GetModuleHandleW(ptr::null()), 1usize as _),
            ..Default::default()
        };
        for (dest, src) in item
            .szTip
            .iter_mut()
            .zip("Codex Theme · 主题服务运行中".encode_utf16())
        {
            *dest = src;
        }
        Shell_NotifyIconW(action, &item);
    }
}

fn open(target: u32) {
    let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    else {
        return;
    };
    let (file, args): (&str, &[&str]) = match target {
        1 => (MANAGER, &[]),
        2 => (MANAGER, &["--diagnose"]),
        3 => (CLI, &["restart"]),
        4 => (CLI, &["stop"]),
        5 => (MANAGER, &["--settings"]),
        _ => return,
    };
    let result = Command::new(root.join(file))
        .args(args)
        .current_dir(root)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if result.is_err() {
        // 服务不依赖公共控件 v6，兼容仅服务模式的无窗口启动。
        thread::spawn(|| unsafe {
            MessageBoxW(
                ptr::null_mut(),
                w!("无法打开管理入口，请用安装包修复。"),
                w!("Codex Theme"),
                MB_ICONERROR,
            );
        });
    }
}

fn menu(hwnd: HWND) {
    // SAFETY: 菜单项均为静态文字，弹出结束后释放本次菜单。
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, text) in [
            (1, w!("打开 Codex Theme")),
            (2, w!("运行诊断")),
            (5, w!("服务设置")),
            (3, w!("重启主题服务")),
            (0, w!("")),
            (4, w!("停止服务并退出")),
        ] {
            AppendMenuW(
                menu,
                if id == 0 { MF_SEPARATOR } else { MF_STRING },
                id,
                text,
            );
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let action = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        open(action as u32);
    }
}

unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: 标准窗口过程，仅处理本窗口已注册的托盘消息。
    unsafe {
        match msg {
            EVENT => match lp as u32 {
                WM_LBUTTONUP => open(1),
                WM_RBUTTONUP => menu(hwnd),
                _ => {}
            },
            WM_DESTROY => {
                icon(hwnd, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ if msg >= 0xc000 && msg == RegisterWindowMessageW(w!("TaskbarCreated")) => {
                icon(hwnd, NIM_ADD)
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn run(tx: mpsc::SyncSender<isize>) {
    // SAFETY: 不可见顶层窗口可在资源管理器重启后收到 TaskbarCreated。
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            CLASS,
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if !hwnd.is_null() {
            if tx.send(hwnd as isize).is_err() {
                DestroyWindow(hwnd);
            } else {
                icon(hwnd, NIM_ADD);
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
        UnregisterClassW(CLASS, instance);
    }
}

#[test]
fn tray_only_for_full_and_stops_with_service() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(".local/installed");
    std::fs::create_dir(root.path().join(".local")).unwrap();
    std::fs::write(root.path().join(MANAGER), b"fixture").unwrap();
    std::fs::write(&file, b"service-only").unwrap();
    assert!(Tray::start(root.path()).is_none());
    std::fs::write(&file, b"full").unwrap();
    let tray = Tray::start(root.path()).unwrap();
    let handle = tray.window as HWND;
    // SAFETY: 检查本测试的隐藏消息窗口，不向系统托盘注册图标。
    assert_eq!(unsafe { IsWindowVisible(handle) }, 0);
    drop(tray);
    assert_eq!(unsafe { IsWindow(handle) }, 0);
}
