//! 仅在用户主动开启后识别商店图标冷启动。没有窗口操作、全局输入钩子或注册表改写。
use super::{Installation, arguments, locate};
use crate::{Result, links, release};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs,
    net::{Ipv4Addr, TcpListener},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0},
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::{
        ProcessStatus::K32EnumProcesses,
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetShellWindow, GetWindowThreadProcessId, IsWindowVisible,
    },
};
use wmi::WMIConnection;

const APP: &str = "OpenAI.Codex_2p2nqsd0c76g0!App";
const LIMIT: Duration = Duration::from_millis(500);

/// 仅在主实例缺席时记录进程编号。首次采样只建立基线，已有进程永不接管。
#[derive(Default)]
pub struct StartMenu {
    previous: Option<HashSet<u32>>,
}

// 枚举失败或数组不够时丢弃本轮，绝不将不完整的列表当作基线。
fn snapshot() -> Option<HashSet<u32>> {
    let mut ids = [0u32; 4096];
    let size = size_of_val(&ids) as u32;
    let mut written = 0;
    // SAFETY: 系统按字节数填充本地数组。
    if unsafe { K32EnumProcesses(ids.as_mut_ptr(), size, &mut written) } == 0 || written >= size {
        return None;
    }
    Some(ids[..written as usize / 4].iter().copied().collect())
}

fn open(pid: u32, rights: u32) -> Option<OwnedHandle> {
    // SAFETY: 成功返回的句柄由 OwnedHandle 独占关闭。
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, 0, pid) };
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn image(handle: HANDLE) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: 仅查询进程映像路径，缓冲区按 UTF-16 字符计数。
    (unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) } != 0)
        .then(|| PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
}

// 只接受主应用标识，排除同一个 EXE 提供的其他应用和未打包程序。
fn main_app(handle: HANDLE) -> bool {
    let mut buf = [0u16; 128];
    let mut size = buf.len() as u32;
    // SAFETY: API 成功时返回的长度包含末尾的零。
    (unsafe { GetApplicationUserModelId(handle, &mut size, buf.as_mut_ptr()) == ERROR_SUCCESS })
        && size as usize == APP.len() + 1
        && buf[..APP.len()].iter().copied().eq(APP.encode_utf16())
}

fn recent(handle: HANDLE) -> bool {
    let mut times = [FILETIME::default(); 4];
    // SAFETY: 四个时间字段均由本函数持有。
    if unsafe {
        GetProcessTimes(
            handle,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        )
    } == 0
    {
        return false;
    }
    let ticks = (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
    let Some(unix) = ticks.checked_sub(116_444_736_000_000_000) else {
        return false;
    };
    let created = SystemTime::UNIX_EPOCH + Duration::from_nanos(unix.saturating_mul(100));
    created.elapsed().is_ok_and(|age| age < LIMIT)
}

// 遇到可见窗口立即中止；枚举本身失败也按不安全处理。
unsafe extern "system" fn check_window(hwnd: HWND, owner: LPARAM) -> i32 {
    let mut pid = 0;
    // SAFETY: 窗口句柄由 EnumWindows 提供，不发送任何消息。
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        i32::from(pid != owner as u32 || IsWindowVisible(hwnd) == 0)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Client {
    process_id: u32,
    parent_process_id: u32,
    session_id: u32,
    executable_path: Option<String>,
    command_line: Option<String>,
}

// 只接管当前系统外壳启动的唯一无参数主程序。协议、自动化、已有主实例和工作进程均跳过。
fn eligible(all: &[Client], pid: u32, shell: u32, exe: &Path) -> bool {
    let Some(app) = all.iter().find(|p| p.process_id == pid) else {
        return false;
    };
    let Some(shell_process) = all.iter().find(|p| p.process_id == shell) else {
        return false;
    };
    let matches = |path: &str| path.eq_ignore_ascii_case(&exe.to_string_lossy());
    let from_start = all.iter().any(|p| p.process_id == app.parent_process_id
        && p.session_id == app.session_id && p.executable_path.as_deref().is_some_and(|path| {
            let Ok(windows) = std::env::var("SystemRoot") else {return false};
            path.eq_ignore_ascii_case(&format!(r"{windows}\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"))
        }));
    if shell == 0
        || (app.parent_process_id != shell && !from_start)
        || app.session_id != shell_process.session_id
        || !app.executable_path.as_deref().is_some_and(matches)
        || !app.command_line.as_deref().is_some_and(|line| {
            let line = line.trim();
            matches(line)
                || line
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .is_some_and(matches)
        })
    {
        return false;
    }
    all.iter()
        .filter(|p| p.session_id == app.session_id && p.process_id != pid && p.process_id != shell)
        .all(|p| {
            let Some(path) = &p.executable_path else {
                return false;
            };
            if !matches(path) {
                return p.parent_process_id != pid && !super::official_path(Path::new(path));
            }
            p.command_line
                .as_deref()
                .and_then(arguments)
                .is_some_and(|args| {
                    if p.parent_process_id == pid && args.iter().any(|v| v == "--type=renderer") {
                        return false;
                    }
                    args.iter()
                        .any(|v| v.starts_with("--type=") || v.starts_with("--user-data-dir="))
                })
        })
}

fn ready(dir: &Path, port: u16) -> bool {
    fs::read(dir.join("start-menu")).is_ok_and(|bytes| bytes == b"1")
        && ["enabled", "port"]
            .iter()
            .all(|name| fs::read_to_string(dir.join(name)).is_ok_and(|v| v == port.to_string()))
}

fn replace(dir: &Path, port: u16, host: &Installation, pid: u32) -> Result<bool> {
    let mut shell = 0;
    // SAFETY: 仅读取本桌面外壳的进程编号。
    unsafe { GetWindowThreadProcessId(GetShellWindow(), &mut shell) };
    if shell == 0 || !ready(dir, port) {
        return Ok(false);
    }
    // 与安装器和卸载流程互斥，不在替换服务或撤销设置时重开应用。
    let Ok(lock) = fs::File::options()
        .write(true)
        .open(dir.join("install.lock"))
    else {
        return Ok(false);
    };
    if lock.try_lock().is_err() {
        return Ok(false);
    }
    let query = format!(
        "SELECT ProcessId,ParentProcessId,SessionId,ExecutablePath,CommandLine FROM Win32_Process WHERE Name='ChatGPT.exe' OR Name='Codex.exe' OR Name='StartMenuExperienceHost.exe' OR ProcessId={shell}"
    );
    let Ok(clients) = WMIConnection::new().and_then(|wmi| wmi.raw_query::<Client>(&query)) else {
        return Ok(false);
    };
    if !eligible(&clients, pid, shell, &host.exe)
        || !locate().is_ok_and(|v| v.exe == host.exe)
        || release::compatible(&host.version).is_err()
        || TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err()
    {
        return Ok(false);
    }
    let Some(handle) = open(pid, PROCESS_SYNCHRONIZE | PROCESS_TERMINATE) else {
        return Ok(false);
    };
    let raw = handle.as_raw_handle();
    let Some(parent) = host.exe.parent() else {
        return Ok(false);
    };
    let mut command = Command::new(&host.exe);
    command
        .current_dir(parent)
        .args(links::arguments(port).split_ascii_whitespace())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: 再次按同一进程句柄核实包、映像、窗口和时限。任何不确定情况都保留原进程。
    if image(raw).as_ref() != Some(&host.exe)
        || !main_app(raw)
        || !ready(dir, port)
        || unsafe { EnumWindows(Some(check_window), pid as LPARAM) } == 0
        || !recent(raw)
    {
        return Ok(false);
    }
    restart(&handle, &mut command)
}

// 等待原进程确实退出再传入参数，避免单实例锁将启动请求转回旧进程。
fn restart(handle: &OwnedHandle, command: &mut Command) -> Result<bool> {
    let raw = handle.as_raw_handle();
    // SAFETY: 仅处理用户开启联动后刚创建且尚未显示的无参数启动进程，不重试终止。
    if unsafe { TerminateProcess(raw, 0) } == 0 {
        return Ok(false);
    }
    if unsafe { WaitForSingleObject(raw, 2000) } != WAIT_OBJECT_0 {
        return Err("原版启动进程退出超时，请重新打开 ChatGPT。".into());
    }
    command
        .spawn()
        .map_err(|_| "无法重新启动 ChatGPT，请关闭原版图标联动后再试。")?;
    Ok(true)
}

impl StartMenu {
    /// 检查新出现的进程。只有匹配官方程序时才执行完整核验。
    pub fn poll(&mut self, dir: &Path, port: u16, host: &Installation) -> Result<bool> {
        let next = snapshot();
        let old = std::mem::replace(&mut self.previous, next);
        let (Some(old), Some(now)) = (old, &self.previous) else {
            return Ok(false);
        };
        for &pid in now.difference(&old) {
            let Some(handle) = open(pid, 0) else { continue };
            let raw = handle.as_raw_handle();
            if image(raw).as_ref() == Some(&host.exe)
                && main_app(raw)
                && recent(raw)
                && replace(dir, port, host, pid)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process, time::Instant};
    const EXE: &str = r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";

    fn client(id: u32, parent: u32, args: &str) -> Client {
        Client {
            process_id: id,
            parent_process_id: parent,
            session_id: 1,
            command_line: Some(format!(r#""{EXE}" {args}"#)),
            executable_path: Some(EXE.into()),
        }
    }

    #[test]
    fn only_bare_shell_launch_without_an_existing_main() {
        let check = |list: &[Client]| eligible(list, 42, 1, Path::new(EXE));
        let mut list = vec![client(1, 0, ""), client(42, 1, "")];
        assert!(check(&list));
        for args in [
            "--type=renderer",
            "--user-data-dir=demo",
            "--open-skydive",
            "codex://new",
            "--remote-debugging-port=45678",
            &links::arguments(45889),
        ] {
            list[1] = client(42, 1, args);
            assert!(!check(&list));
        }
        list[1] = client(42, 9, "");
        assert!(!check(&list));
        list[1] = client(42, 1, "");
        list[1].session_id = 2;
        assert!(!check(&list));
        list[1].session_id = 1;
        list.push(client(51, 1, "--user-data-dir=demo"));
        assert!(check(&list));
        list[2] = client(51, 1, "");
        assert!(!check(&list));
        list[2] = client(51, 1, &links::arguments(45889));
        assert!(!check(&list));
        list[2] = client(51, 42, "--type=renderer");
        assert!(!check(&list));
        list[2].executable_path = Some(r"C:\bin\codex.exe".into());
        assert!(!check(&list));
        list[2].executable_path = None;
        assert!(!check(&list));
    }

    #[test]
    fn switch_requires_matching_install_and_port() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for key in ["enabled", "port", "start-menu"] {
            assert!(!ready(dir, 43210));
            fs::write(
                dir.join(key),
                if key == "start-menu" { "1" } else { "43210" },
            )
            .unwrap();
        }
        assert!(ready(dir, 43210));
        assert!(!ready(dir, 43211));
        fs::remove_file(dir.join("enabled")).unwrap();
        assert!(!ready(dir, 43210));
    }

    #[test]
    fn idle_baseline_excludes_current_process() {
        let start = Instant::now();
        for _ in 0..100 {
            assert!(snapshot().unwrap().contains(&process::id()));
        }
        eprintln!("100 次进程编号采样耗时 {:?}", start.elapsed());
        let handle = open(process::id(), 0).unwrap();
        assert!(!main_app(handle.as_raw_handle()));
    }

    #[test]
    fn restart_only_our_own_test_child() {
        const KEY: &str = "CODEX_THEME_TEST_CHILD";
        if let Ok(mode) = std::env::var(KEY) {
            if mode == "idle" {
                std::thread::sleep(Duration::from_secs(4));
            } else {
                fs::write(Path::new(&mode).join("started"), b"1").unwrap();
            }
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let fixture = || {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "windows::launch::tests::restart_only_our_own_test_child",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null());
            cmd
        };
        let mut original = fixture().env(KEY, "idle").spawn().unwrap();
        let handle = open(original.id(), PROCESS_SYNCHRONIZE | PROCESS_TERMINATE).unwrap();
        assert!(recent(handle.as_raw_handle()));
        let started = restart(&handle, fixture().env(KEY, tmp.path())).unwrap();
        assert!(started && original.wait().unwrap().success());
        let until = Instant::now() + Duration::from_secs(3);
        while !tmp.path().join("started").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(tmp.path().join("started")).unwrap(), b"1");
    }
}
