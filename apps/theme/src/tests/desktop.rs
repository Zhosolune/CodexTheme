//! 用独立的不可见 Windows 桌面核对发行窗口。只导航，不触发安装或卸载。
use codex_theme::{deployment::MANAGER, release};
use std::{
    ffi::OsStr,
    fs,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{StationsAndDesktops::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

struct Desktop(HDESK);
impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: 不切换用户桌面，进程回收后只释放本次句柄。
        unsafe {
            CloseDesktop(self.0);
        }
    }
}
struct App(HANDLE, u32);
impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: 超时只回收本测试通过 CreateProcessW 直接创建的进程。
        unsafe {
            if WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT {
                TerminateProcess(self.0, 1);
                WaitForSingleObject(self.0, 3000);
            }
            CloseHandle(self.0);
        }
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn start(exe: &Path, args: &str, root: &Path, desktop: &mut [u16]) -> App {
    let mut environment = Vec::new();
    for (key, value) in std::env::vars_os() {
        if ["LOCALAPPDATA", "CODEX_HOME", "USERPROFILE"]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
        {
            continue;
        }
        environment.extend(key.encode_wide());
        environment.push(61);
        environment.extend(wide(value));
    }
    for name in ["LOCALAPPDATA", "CODEX_HOME", "USERPROFILE"] {
        environment.extend(wide(format!("{name}={}", root.display())));
    }
    environment.push(0);
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as _,
        lpDesktop: desktop.as_mut_ptr(),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let mut line = wide(format!("\"{}\" {args}", exe.display()));
    // SAFETY: 所有指针的存储保持至 CreateProcessW 完成。显式使用隔离桌面和独立用户目录。
    unsafe {
        assert_ne!(
            CreateProcessW(
                wide(exe).as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                wide(root).as_ptr(),
                &startup,
                &mut process
            ),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        CloseHandle(process.hThread);
    }
    App(process.hProcess, process.dwProcessId)
}

struct Find {
    pid: u32,
    window: HWND,
}
unsafe extern "system" fn find(hwnd: HWND, lp: LPARAM) -> i32 {
    let mut pid = 0;
    let mut class = [0; 64];
    // SAFETY: 参数仅在同步枚举中借用，严格按本测试进程和窗口类匹配。
    unsafe {
        let data = &mut *(lp as *mut Find);
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == data.pid && IsWindowVisible(hwnd) != 0 {
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), 64) as usize;
            if String::from_utf16_lossy(&class[..len]) == "CodexTheme.Desktop" {
                data.window = hwnd;
                return 0;
            }
        }
    }
    1
}

fn button(desk: &Desktop, proc: &App, label: &str) -> (HWND, HWND) {
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(9),
            "没有找到按钮 {label}"
        );
        let mut data = Find {
            pid: proc.1,
            window: null_mut(),
        };
        // SAFETY: 仅查询已匹配到的本轮窗口。系统消息有超时，不执行外部命令。
        unsafe {
            assert_eq!(WaitForSingleObject(proc.0, 0), WAIT_TIMEOUT, "窗口提前退出");
            EnumDesktopWindows(desk.0, Some(find), (&mut data as *mut Find) as isize);
            if !data.window.is_null() {
                for id in 101..120 {
                    let child = GetDlgItem(data.window, id);
                    if child.is_null() {
                        continue;
                    }
                    let mut text = [0u16; 128];
                    let mut len = 0;
                    SendMessageTimeoutW(
                        child,
                        WM_GETTEXT,
                        text.len(),
                        text.as_mut_ptr() as isize,
                        SMTO_ABORTIFHUNG,
                        300,
                        &mut len,
                    );
                    if len < text.len() && String::from_utf16_lossy(&text[..len]) == label {
                        return (data.window, child);
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "需要已打包的发行程序和创建隔离桌面的权限"]
fn isolated_manager_windows() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut name = wide(format!("CodexTheme-{}", uuid::Uuid::new_v4()));
    // SAFETY: 不调用 SwitchDesktop，创建失败时直接终止测试。
    let desk =
        Desktop(unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) });
    assert!(
        !desk.0.is_null(),
        "创建独立桌面失败 {}",
        std::io::Error::last_os_error()
    );
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let setup = root.join("setup.exe");
    let manager = root.join(MANAGER);
    let arch = if release::ARCH == "x64" {
        "x86_64"
    } else {
        "aarch64"
    };
    fs::copy(
        repo.join(format!("dist/CodexTheme-Setup-{}.exe", release::ARCH)),
        &setup,
    )
    .unwrap();
    fs::copy(
        repo.join(format!("target/{arch}-pc-windows-msvc/release/{MANAGER}")),
        &manager,
    )
    .unwrap();
    fs::create_dir_all(root.join(".local")).unwrap();
    fs::write(root.join(".local/installed"), b"full").unwrap();
    fs::write(root.join(".local/version"), release::CURRENT).unwrap();
    for (exe, args, first, nav, after) in [
        (&setup, "", "立即安装", "使用帮助", "安装"),
        (&manager, "", "启动服务", "服务设置", "登录自动启动，已关闭"),
        (&manager, "--uninstall", "确认卸载", "取消", "修复安装"),
    ] {
        let app = start(exe, args, root, &mut name);
        let (hwnd, _) = button(&desk, &app, first);
        let (_, target) = button(&desk, &app, nav);
        // SAFETY: 仅点击帮助、设置和取消。操作局限于本轮独立桌面的窗口。
        unsafe {
            PostMessageW(target, BM_CLICK, 0, 0);
        }
        button(&desk, &app, after);
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            assert_eq!(WaitForSingleObject(app.0, 5000), WAIT_OBJECT_0);
            let mut code = 1;
            GetExitCodeProcess(app.0, &mut code);
            assert_eq!(code, 0);
        }
    }
    assert_eq!(fs::read(root.join(".local/installed")).unwrap(), b"full");
    tmp.close().unwrap();
}
