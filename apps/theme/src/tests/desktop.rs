//! 用独立的不可见 Windows 桌面核对发行窗口。只启停临时目录的服务，不安装或卸载。
use codex_theme::{
    deployment::{CLI, MANAGER},
    links::SERVICE,
    registration, release,
    target::Target,
    windows,
};
use std::{
    ffi::OsStr,
    fs,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::Command,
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
    manager: Option<u32>,
    window: HWND,
}
unsafe extern "system" fn find(hwnd: HWND, lp: LPARAM) -> i32 {
    let mut pid = 0;
    let mut class = [0; 64];
    // SAFETY: 参数仅在同步枚举中借用，严格按本测试进程和窗口类匹配。
    unsafe {
        let data = &mut *(lp as *mut Find);
        GetWindowThreadProcessId(hwnd, &mut pid);
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), 64) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        let matches = match data.manager {
            Some(id) => pid == id && class == "CodexTheme.Desktop" && IsWindowVisible(hwnd) != 0,
            None => class.starts_with("CodexTheme."),
        };
        if matches {
            data.window = hwnd;
            return 0;
        }
    }
    1
}

fn window(desk: &Desktop, manager: Option<u32>) -> HWND {
    let mut data = Find {
        manager,
        window: null_mut(),
    };
    // SAFETY: 同步枚举本轮独占的桌面。空桌面也可能返回 FALSE，先清除旧错误。
    unsafe {
        SetLastError(ERROR_SUCCESS);
        if EnumDesktopWindows(desk.0, Some(find), (&mut data as *mut Find) as isize) == 0
            && data.window.is_null()
        {
            assert_eq!(GetLastError(), ERROR_SUCCESS, "无法枚举隔离桌面");
        }
    }
    data.window
}

fn control_text(child: HWND) -> String {
    let mut text = [0u16; 4096];
    let mut len = 0;
    // SAFETY: 只读取本轮窗口的控件，系统负责 WM_GETTEXT 的跨进程复制。
    unsafe {
        SendMessageTimeoutW(
            child,
            WM_GETTEXT,
            text.len(),
            text.as_mut_ptr() as isize,
            SMTO_ABORTIFHUNG,
            300,
            &mut len,
        );
    }
    String::from_utf16_lossy(&text[..len])
}

fn button(desk: &Desktop, proc: &App, label: &str) -> (HWND, HWND) {
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(9),
            "没有找到按钮 {label}"
        );
        let hwnd = window(desk, Some(proc.1));
        // SAFETY: 仅查询已匹配到的本轮窗口。系统消息有超时，不执行外部命令。
        unsafe {
            assert_eq!(WaitForSingleObject(proc.0, 0), WAIT_TIMEOUT, "窗口提前退出");
            if !hwnd.is_null() {
                for id in 101..120 {
                    let child = GetDlgItem(hwnd, id);
                    if !child.is_null() && control_text(child) == label {
                        return (hwnd, child);
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn click(desk: &Desktop, app: &App, label: &str) {
    let (_, target) = button(desk, app, label);
    // SAFETY: 仅向本轮独立桌面中已匹配的按钮投递消息。
    assert_ne!(unsafe { PostMessageW(target, BM_CLICK, 0, 0) }, 0);
}

fn close(app: App, hwnd: HWND) {
    // SAFETY: 向对应进程的管理窗口发送关闭请求，核实整个进程正常退出。
    unsafe {
        assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
        assert_eq!(WaitForSingleObject(app.0, 5000), WAIT_OBJECT_0);
        let mut code = 1;
        GetExitCodeProcess(app.0, &mut code);
        assert_eq!(code, 0);
    }
}

struct TestService<'a>(&'a Path);
impl Drop for TestService<'_> {
    fn drop(&mut self) {
        // 即使中途断言失败，也只通过本轮临时目录的启用标记通知退出。
        let _ = fs::remove_file(self.0.join("enabled"));
        let limit = Instant::now() + Duration::from_secs(5);
        while registration::service_running(self.0) && Instant::now() < limit {
            thread::sleep(Duration::from_millis(50));
        }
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
    let bin = repo.join(format!("target/{arch}-pc-windows-msvc/release"));
    for file in [MANAGER, SERVICE] {
        fs::copy(bin.join(file), root.join(file)).unwrap();
    }
    // 让安装包优先识别同目录的安装，避免沿用真实注册位置。标识在新装范围之外，
    // 不创建原版联动和自动检查标记，已完成迁移，无须修改任何登录项或快捷方式。
    let dir = root.join(".local/resident");
    fs::create_dir_all(&dir).unwrap();
    const INSTALLATION: u16 = 1;
    if let Ok(host) = windows::locate()
        && let Ok(Some(client)) = windows::existing(&host.exe, Target::Main)
    {
        assert!(!client.belongs_to(INSTALLATION), "拒绝安装标识碰撞");
    }
    for file in ["port", "enabled", "native-startup"] {
        fs::write(dir.join(file), INSTALLATION.to_string()).unwrap();
    }
    fs::write(dir.join("no-login"), b"1").unwrap();
    let service = TestService(&dir);
    fs::write(root.join(".local/installed"), b"full").unwrap();
    // 新安装包与旧服务的离线升级路径，测试只进入确认页，不修改服务。
    fs::write(root.join(".local/version"), "0.1.0").unwrap();
    let app = start(&setup, "", root, &mut name);
    let (hwnd, _) = button(&desk, &app, "立即更新");
    click(&desk, &app, "立即更新");
    button(&desk, &app, "确认更新");
    click(&desk, &app, "取消");
    button(&desk, &app, "立即更新");
    close(app, hwnd);
    assert_eq!(
        fs::read_to_string(root.join(".local/version")).unwrap(),
        "0.1.0"
    );
    fs::write(root.join(".local/version"), release::CURRENT).unwrap();
    for (exe, args, first, nav, after) in [
        (&setup, "", "启动服务", "使用帮助", "返回"),
        (
            &manager,
            "--settings",
            "登录自动启动，已关闭",
            "返回",
            "程序维护",
        ),
        (&manager, "--uninstall", "确认卸载", "取消", "修复安装"),
    ] {
        let app = start(exe, args, root, &mut name);
        let (hwnd, _) = button(&desk, &app, first);
        click(&desk, &app, nav);
        button(&desk, &app, after);
        close(app, hwnd);
    }
    let app = start(&manager, "", root, &mut name);
    click(&desk, &app, "启动服务");
    let (hwnd, _) = button(&desk, &app, "重启服务");
    let limit = Instant::now() + Duration::from_secs(5);
    while !dir.join("status").exists() {
        assert!(Instant::now() < limit, "未写入服务状态");
        thread::sleep(Duration::from_millis(50));
    }
    let owner = fs::read(dir.join("owner")).unwrap();
    close(app, hwnd);
    let check = || {
        assert!(registration::service_running(&dir));
        assert_eq!(fs::read(dir.join("owner")).unwrap(), owner);
        assert!(window(&desk, None).is_null(), "仍有管理或托盘窗口");
    };
    check();
    let mut previous = None;
    for exe in [&setup, &manager] {
        let app = start(exe, "", root, &mut name);
        let (hwnd, _) = button(&desk, &app, "重启服务");
        button(&desk, &app, "检查更新");
        click(&desk, &app, "服务设置");
        button(&desk, &app, "自动检查更新，已关闭");
        click(&desk, &app, "返回");
        click(&desk, &app, "关于软件");
        button(&desk, &app, "检查更新");
        click(&desk, &app, "返回");
        click(&desk, &app, "运行诊断");
        button(&desk, &app, "复制报告");
        // SAFETY: 只读取刚完成诊断的测试窗口中的报告控件。
        let report = control_text(unsafe { GetDlgItem(hwnd, 80) });
        assert!(report.contains("常驻服务正在运行"), "{report}");
        assert!(report.starts_with(|c: char| c.is_ascii_digit()));
        assert!(report.contains(&format!("服务 v{}", release::CURRENT)));
        if let Some(older) = previous {
            click(&desk, &app, "上一份");
            button(&desk, &app, "下一份");
            // SAFETY: 读取同一临时安装中由上一次检查保存的报告。
            assert_eq!(control_text(unsafe { GetDlgItem(hwnd, 80) }), older);
        }
        previous = Some(report);
        close(app, hwnd);
        check();
    }
    let app = start(&manager, "", root, &mut name);
    click(&desk, &app, "停止服务");
    button(&desk, &app, "取消");
    click(&desk, &app, "停止服务");
    let (hwnd, _) = button(&desk, &app, "启动服务");
    close(app, hwnd);
    let app = start(&manager, "", root, &mut name);
    let (hwnd, _) = button(&desk, &app, "启动服务");
    close(app, hwnd);
    assert!(!registration::service_running(&dir));
    assert_eq!(
        fs::read_to_string(dir.join("enabled")).unwrap(),
        INSTALLATION.to_string()
    );
    assert_eq!(fs::read(root.join(".local/installed")).unwrap(), b"full");

    // CLI 退出时，调用方必须立即读到 JSON 结尾，不能等到后台服务停止。
    fs::create_dir(root.join("bin")).unwrap();
    fs::copy(bin.join("codex-theme.exe"), root.join(CLI)).unwrap();
    let mut command = Command::new(root.join(CLI));
    command
        .current_dir(root)
        .env("CODEX_HOME", root)
        .env("USERPROFILE", root)
        .env("LOCALAPPDATA", root)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["start", "--json"]);
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(command.output());
    });
    let output = rx
        .recv_timeout(Duration::from_secs(8))
        .expect("后台服务仍占用命令行输出")
        .unwrap();
    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["running"], true);
    assert!(registration::service_running(&dir));
    drop(service);
    tmp.close().unwrap();
}
