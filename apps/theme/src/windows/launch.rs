//! 原版入口冷启动监听。没有窗口操作、全局输入钩子或注册表改写。
use super::{
    arguments, identity, locate, official_path,
    processes::{Client, capture, command_line, image, open},
};
use crate::{Result, links, release};

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::null,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0},
    System::{
        ProcessStatus::K32EnumProcesses,
        Threading::{
            CREATE_SUSPENDED, CreateProcessW, GetProcessTimes, PROCESS_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, ResumeThread, STARTUPINFOW, TerminateProcess,
            WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetShellWindow, GetWindowThreadProcessId, IsWindowVisible,
    },
};

const DISCOVERY: Duration = Duration::from_millis(500);
const VALIDATION: Duration = Duration::from_millis(400);
const LAST_LAUNCH: &str = "last-launch";
const BURST: Duration = Duration::from_secs(10);

/// 首次采样只建立基线，已有进程永不接管。跨越客户端退出持续观察，防止快速重开漏检。
#[derive(Default)]
pub struct StartMenu {
    previous: Option<HashSet<u32>>,
    deferred: HashMap<u32, Instant>,
    launches: VecDeque<Instant>,
    failed: Option<Instant>,
}

// 列表装满时扩大缓冲区重新读取，绝不把截断结果作为基线。
fn snapshot() -> Option<HashSet<u32>> {
    let mut ids = vec![0u32; 1024];
    loop {
        let size = (ids.len() * size_of::<u32>()) as u32;
        let mut written = 0;
        // SAFETY: 系统按字节数填充本地数组。
        if unsafe { K32EnumProcesses(ids.as_mut_ptr(), size, &mut written) } == 0 || written == 0 {
            return None;
        }
        if written < size {
            return Some(ids[..written as usize / 4].iter().copied().collect());
        }
        if ids.len() >= 65536 {
            return None;
        }
        ids.resize(ids.len() * 2, 0);
    }
}

fn age(handle: HANDLE) -> Option<Duration> {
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
        return None;
    }
    let ticks = (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
    let unix = ticks.checked_sub(116_444_736_000_000_000)?;
    let created = SystemTime::UNIX_EPOCH + Duration::from_nanos(unix.saturating_mul(100));
    created.elapsed().ok()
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

type Check = std::result::Result<(), &'static str>;

// 创建进程时可以单独指定程序路径。无引号的完整路径含空格时，按 argv 拆分会误判为带参数。
fn bare(line: &str, exe: &Path) -> bool {
    let line = line.trim();
    let path = line
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(line);
    identity::same_executable(Path::new(path), exe)
}

// 只接管当前系统外壳启动的唯一无参数主程序。协议、自动化、已有主实例和工作进程均跳过。
fn eligible(all: &[Client], pid: u32, shell: u32, exe: &Path) -> Check {
    let app = all
        .iter()
        .find(|p| p.process_id == pid)
        .ok_or("进程已退出")?;
    let shell_process = all
        .iter()
        .find(|p| p.process_id == shell)
        .ok_or("无法核对系统外壳")?;
    let matches = |path: &str| identity::same_executable(Path::new(path), exe);
    let from_system_ui = all.iter().any(|p| {
        if p.process_id != app.parent_process_id || p.session_id != app.session_id {
            return false;
        }
        let (Some(path), Ok(windows)) = (&p.executable_path, std::env::var("SystemRoot")) else {
            return false;
        };
        path.eq_ignore_ascii_case(&format!(r"{windows}\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"))
            || path.eq_ignore_ascii_case(&format!(r"{windows}\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"))
    });

    if shell == 0
        || (app.parent_process_id != shell && !from_system_ui)
        || app.session_id != shell_process.session_id
    {
        return Err("启动来源不匹配");
    }
    let line = app.command_line.as_deref().ok_or("无法核实启动参数")?;
    if !app.executable_path.as_deref().is_some_and(matches) || !bare(line, exe) {
        return Err("不是无参数启动");
    }
    for p in all
        .iter()
        .filter(|p| p.session_id == app.session_id && p.process_id != pid && p.process_id != shell)
    {
        let path = p.executable_path.as_deref().ok_or("无法核对其他实例")?;
        if !matches(path) {
            if p.parent_process_id == pid || super::official_path(Path::new(path)) {
                return Err("检测到工作进程或其他版本");
            }
            continue;
        }
        let args = p
            .command_line
            .as_deref()
            .and_then(arguments)
            .ok_or("无法核对其他实例参数")?;
        if p.parent_process_id == pid && args.iter().any(|v| v == "--type=renderer") {
            return Err("渲染进程已启动");
        }
        if !args
            .iter()
            .any(|v| v.starts_with("--type=") || v.starts_with("--user-data-dir="))
        {
            return Err("已有主实例");
        }
    }
    Ok(())
}

fn ready(dir: &Path, installation: u16) -> bool {
    fs::read(dir.join("start-menu")).is_ok_and(|bytes| bytes == b"1")
        && ["enabled", "port"].iter().all(|name| {
            fs::read_to_string(dir.join(name)).is_ok_and(|v| v == installation.to_string())
        })
}

// 两段时间分别受限。系统时钟变化或停顿也不能使已运行的实例重新获得资格。
fn timing(detected: Duration, elapsed: Duration, current: Duration) -> Check {
    if detected >= DISCOVERY {
        return Err("发现进程过晚");
    }
    if elapsed >= VALIDATION || current < detected || current >= DISCOVERY + VALIDATION {
        return Err("核验超时");
    }
    Ok(())
}

// 仅在核验时限内等待短暂锁竞争，真正的安装占用仍保留普通启动。
fn maintenance_guard(dir: &Path, started: Instant) -> std::result::Result<fs::File, &'static str> {
    let lock = fs::File::options()
        .write(true)
        .open(dir.join("install.lock"))
        .map_err(|_| "安装锁不可用")?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < Duration::from_millis(80) => {
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(_) => return Err("正在维护安装"),
        }
    }
}

// 替换前只创建挂起进程。任一核验失败时回收候选，原版进程保持运行。
struct Pending {
    process: OwnedHandle,
    thread: OwnedHandle,
    pid: u32,
    started: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.started {
            // SAFETY: 只有本轮创建且未恢复执行的子进程才进入此分支。
            unsafe {
                TerminateProcess(self.process.as_raw_handle(), 1);
                WaitForSingleObject(self.process.as_raw_handle(), 1000);
            }
        }
    }
}

impl Pending {
    // 仅使用包族专属的执行别名；即使路径在检查后被换掉，也不会执行未通过身份校验的进程。
    fn create(exe: &Path, installation: u16) -> std::result::Result<Self, &'static str> {
        let args = links::arguments(installation);
        let pending = Self::suspended(exe, &args)?;
        if !command_line(pending.process.as_raw_handle())
            .as_deref()
            .and_then(arguments)
            .is_some_and(|actual| {
                actual
                    .iter()
                    .map(String::as_str)
                    .eq(args.split_ascii_whitespace())
            })
        {
            return Err("官方别名未保留联动参数");
        }
        Ok(pending)
    }

    // 生产只传入由本安装生成的联动参数，测试可用空参数模拟原版图标创建的主进程。
    fn suspended(exe: &Path, args: &str) -> std::result::Result<Self, &'static str> {
        let alias = identity::checked_alias(exe).map_err(|_| "官方应用执行别名不可用")?;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let alias = alias.to_str().ok_or("无法读取别名路径")?;
        let cwd = wide(
            exe.parent()
                .and_then(Path::to_str)
                .ok_or("无法定位安装目录")?,
        );
        let mut line = if args.is_empty() {
            wide(&format!(r#""{}""#, exe.display()))
        } else {
            wide(&format!(r#""{alias}" {args}"#))
        };
        let app = wide(alias);
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: 所有 UTF-16 缓冲区在调用期间有效，不继承句柄，成功时立即接管两个句柄。
        let pending = unsafe {
            if CreateProcessW(
                app.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED,
                null(),
                cwd.as_ptr(),
                &startup,
                &mut info,
            ) == 0
            {
                return Err("无法通过官方应用执行别名创建进程");
            }
            Self {
                process: OwnedHandle::from_raw_handle(info.hProcess),
                thread: OwnedHandle::from_raw_handle(info.hThread),
                pid: info.dwProcessId,
                started: false,
            }
        };
        let raw = pending.process.as_raw_handle();
        if !identity::matches(raw, exe) {
            return Err("候选进程的商店包身份不匹配");
        }
        Ok(pending)
    }

    // 原进程确认退出后，才让通过核验的同一个候选进程执行。
    fn resume(mut self) -> Result<()> {
        // SAFETY: 主线程属于本轮创建的挂起进程，未在其他地方恢复。
        if unsafe { ResumeThread(self.thread.as_raw_handle()) } != 1 {
            return Err("无法继续启动 ChatGPT，请关闭原版图标联动后重试。".into());
        }
        self.started = true;
        Ok(())
    }
}

// 在所有慢操作之后再次读取进程树，按同一进程句柄检查窗口和年龄。
fn validate(
    dir: &Path,
    installation: u16,
    exe: &Path,
    pid: u32,
    detected: Duration,
    started: Instant,
) -> std::result::Result<(OwnedHandle, fs::File, Pending), &'static str> {
    if detected >= DISCOVERY {
        return Err("发现进程过晚");
    }
    let mut shell = 0;
    // SAFETY: 仅读取本桌面外壳的进程编号。
    unsafe { GetWindowThreadProcessId(GetShellWindow(), &mut shell) };
    if shell == 0 {
        return Err("系统外壳不可用");
    }
    let lock = maintenance_guard(dir, started)?;
    if !ready(dir, installation) {
        return Err("开关或安装标识已变更");
    }
    let host = locate()
        .ok()
        .filter(|v| {
            identity::same_executable(&v.exe, exe) && release::compatible(&v.version).is_ok()
        })
        .ok_or("客户端版本或路径已变更")?;
    let handle = open(pid, PROCESS_SYNCHRONIZE | PROCESS_TERMINATE).ok_or("无法取得新进程句柄")?;
    let raw = handle.as_raw_handle();
    if !identity::matches(raw, exe) {
        return Err("应用标识或路径不匹配");
    }
    let pending = Pending::create(&host.exe, installation)?;
    let mut snapshot = capture(Some(shell)).map_err(|_| "无法核对进程树")?;
    // 唯一豁免的是本轮保有句柄、尚未运行的候选进程。
    snapshot.clients.retain(|p| p.process_id != pending.pid);
    eligible(&snapshot.clients, pid, shell, exe)?;
    // 快照只查询已知映像的命令行，其他直接子进程同样可能是已启动的工作进程。
    if snapshot.parents.iter().any(|(child, parent)| {
        *parent == pid && !snapshot.clients.iter().any(|p| p.process_id == *child)
    }) {
        return Err("检测到其他子进程");
    }
    if !ready(dir, installation) {
        return Err("开关或安装标识已变更");
    }
    // SAFETY: 回调只读窗口归属，保留已显示或核验失败的进程。
    if unsafe { EnumWindows(Some(check_window), pid as LPARAM) } == 0 {
        return Err("窗口已显示或无法核验");
    }
    let current = age(raw).ok_or("无法核对创建时间")?;
    timing(detected, started.elapsed(), current)?;
    Ok((handle, lock, pending))
}

// 仅保存最近一次结果，参数、目录、端口和会话信息不写入文件。
fn record(dir: &Path, detected: Option<Duration>, elapsed: Duration, reason: &str) {
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let ms = detected
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|| "未知".to_string());
    let detail = format!(
        "{timestamp} · 发现 {ms} ms · 核验 {} ms · {reason}",
        elapsed.as_millis()
    );
    let _ = crate::storage::atomic_write(&dir.join(LAST_LAUNCH), detail.as_bytes());
}

/// 最近一次冷启动判定，独立于持续刷新的连接状态。
pub fn last_launch(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join(LAST_LAUNCH))
        .ok()
        .map(|v| v.chars().take(160).collect())
}

fn replace(dir: &Path, installation: u16, exe: &Path, pid: u32, raw: HANDLE) -> Result<bool> {
    let started = Instant::now();
    let detected = age(raw);
    let result = detected
        .ok_or("无法核对创建时间")
        .and_then(|age| validate(dir, installation, exe, pid, age, started));
    let elapsed = started.elapsed();
    match result {
        Err(reason) => {
            record(dir, detected, elapsed, &format!("跳过 · {reason}"));
            Ok(false)
        }
        Ok((handle, _lock, pending)) => {
            let result = restart(&handle, || pending.resume());
            let reason = match &result {
                Ok(true) => "已核验商店身份并通过官方别名重开，等待连接",
                Ok(false) => "跳过 · 进程已退出或无法结束",
                Err(e) => e.as_str(),
            };
            record(dir, detected, elapsed, reason);
            result
        }
    }
}

// 等待原进程确实退出再传入参数，避免单实例锁将启动请求转回旧进程。
fn restart(handle: &OwnedHandle, start: impl FnOnce() -> Result<()>) -> Result<bool> {
    let raw = handle.as_raw_handle();
    // SAFETY: 仅处理用户开启联动后刚创建且尚未显示的无参数启动进程，不重试终止。
    if unsafe { TerminateProcess(raw, 0) } == 0 {
        return Ok(false);
    }
    if unsafe { WaitForSingleObject(raw, 2000) } != WAIT_OBJECT_0 {
        return Err("原版启动进程退出超时，请重新打开 ChatGPT。".into());
    }
    start()?;
    Ok(true)
}

impl StartMenu {
    // 按真正发起的重开限频。带标记的重开进程不参与接管，也不消耗用户再次启动的机会。
    fn limited(&mut self, now: Instant) -> bool {
        while self
            .launches
            .front()
            .is_some_and(|t| now.duration_since(*t) >= BURST)
        {
            self.launches.pop_front();
        }
        self.launches.len() >= 3 || self.failed.is_some_and(|t| now.duration_since(t) < BURST)
    }

    /// 创建线程前先取进程基线，线程调度期间发生的启动也能被发现。
    pub fn begin() -> Self {
        Self {
            previous: snapshot(),
            ..Self::default()
        }
    }

    // 单次枚举失败保留上轮完整结果。只有从未成功采样时才建立基线。
    fn arrivals(&mut self, next: Option<HashSet<u32>>) -> Vec<u32> {
        let Some(next) = next else { return Vec::new() };
        let mut new = self
            .previous
            .as_ref()
            .map(|old| next.difference(old).copied().collect::<Vec<_>>())
            .unwrap_or_default();
        self.deferred.retain(|pid, _| next.contains(pid));
        new.extend(self.deferred.keys().copied());
        self.previous = Some(next);
        new
    }

    // 创建初期可能暂时读不到映像或命令行。只重试只读发现，绝不重试已判定的接管。
    fn defer(&mut self, pid: u32, first: Instant) -> bool {
        if first.elapsed() >= Duration::from_millis(150) {
            return false;
        }
        self.deferred.insert(pid, first);
        true
    }

    // 仅将来源待核对的无参数主程序交给后续核验。保留句柄直到核验完毕，避免 PID 复用。
    fn recognize(&mut self, dir: &Path, pid: u32) -> Option<(std::path::PathBuf, OwnedHandle)> {
        let first = self.deferred.remove(&pid).unwrap_or_else(Instant::now);
        let Some(handle) = open(pid, 0) else {
            self.defer(pid, first);
            return None;
        };
        let raw = handle.as_raw_handle();
        let Some(exe) = image(raw) else {
            self.defer(pid, first);
            return None;
        };
        if !official_path(&exe) {
            return None;
        }
        let Some(line) = command_line(raw).filter(|s| !s.trim().is_empty()) else {
            if !self.defer(pid, first) {
                record(dir, age(raw), Duration::ZERO, "跳过 · 无法读取启动参数");
            }
            return None;
        };
        if bare(&line, &exe) {
            return Some((exe, handle));
        }
        // 不让子进程或带联动标记的重开进程覆盖最近一次主进程判定。
        if !arguments(&line).is_some_and(|args| {
            args.iter()
                .any(|a| a.starts_with("--type=") || a == super::MAIN_MARKER)
        }) {
            record(
                dir,
                age(raw),
                Duration::ZERO,
                "跳过 · 带有自定义启动参数或路径不匹配",
            );
        }
        None
    }

    /// 按新进程的实际映像识别候选。每次接管前独立检查当前商店路径及兼容性。
    pub fn poll(&mut self, dir: &Path, installation: u16) -> Result<bool> {
        for pid in self.arrivals(snapshot()) {
            let Some((exe, handle)) = self.recognize(dir, pid) else {
                continue;
            };
            let raw = handle.as_raw_handle();
            if self.limited(Instant::now()) {
                record(dir, age(raw), Duration::ZERO, "跳过 · 短时重开保护");
                continue;
            }
            match replace(dir, installation, &exe, pid, raw) {
                Ok(false) => continue,
                Ok(true) => {
                    self.launches.push_back(Instant::now());
                    return Ok(true);
                }
                Err(e) => {
                    self.failed = Some(Instant::now());
                    return Err(e);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::{self, Command, Stdio},
        time::Instant,
    };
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
    #[ignore = "仅挂起创建并回收本轮别名进程，不执行客户端代码"]
    fn verify_suspended_alias() {
        let host = locate().unwrap();
        let start = Instant::now();
        let pending = Pending::create(&host.exe, 43123).unwrap();
        eprintln!("别名包身份、映像及参数核验耗时 {:?}", start.elapsed());
        assert!(!pending.started);
    }

    #[test]
    #[ignore = "用本轮两个挂起的商店进程模拟原版图标接力，不运行日常配置"]
    fn isolated_start_menu_handoff() {
        use super::super::{MAIN_BUSY, find_instance, processes::Snapshot};
        use crate::target::Target;
        use std::net::TcpListener;
        let host = locate().unwrap();
        // 故意占住旧端口，新联动不应尝试绑定它。
        let busy = TcpListener::bind("127.0.0.1:0").unwrap();
        let id = busy.local_addr().unwrap().port();
        let temp = tempfile::tempdir().unwrap();
        let mut samples = Vec::new();
        let mut menu = StartMenu::begin();
        for round in 0..30 {
            let original = Pending::suspended(&host.exe, "").unwrap();
            // 只对测试自己创建的挂起 PID 调用正式识别逻辑，模拟首轮采样失败和不同轮询相位。
            if round % 3 == 0 {
                assert!(menu.arrivals(None).is_empty());
            }
            std::thread::sleep(Duration::from_millis(round % 31));
            assert!(menu.arrivals(snapshot()).contains(&original.pid));
            let (exe, discovered) = menu.recognize(temp.path(), original.pid).unwrap();
            assert!(identity::same_executable(&exe, &host.exe));
            if round == 0 {
                let registered = host.exe.to_str().unwrap();
                eprintln!("注册路径与进程映像路径不同：{}", host.exe != exe);
                assert!(bare(registered, &exe));
                assert!(!bare(&format!(r#""{registered}" --open-skydive"#), &exe));
                assert!(!bare(&format!("{registered} --type=renderer"), &exe));
            }
            let handle = discovered.as_raw_handle();
            let start = Instant::now();
            assert!(identity::matches(handle, &host.exe));
            let seen = age(handle).unwrap();
            let pending = Pending::create(&host.exe, id).unwrap();
            // 仅模拟系统外壳和父子关系。路径、参数、包身份与进程创建时间均取自真实句柄。
            let shell = process::id();
            let mut parent = client(shell, 0, "");
            parent.executable_path = Some(r"C:\Windows\explorer.exe".into());
            let app = Client {
                process_id: original.pid,
                parent_process_id: shell,
                session_id: parent.session_id,
                command_line: command_line(handle),
                executable_path: image(handle).map(|p| p.display().to_string()),
            };
            let clients = vec![parent, app];
            eligible(&clients, original.pid, shell, &exe).unwrap();
            eligible(&clients, original.pid, shell, &host.exe).unwrap();
            // 仅用本轮挂起进程模拟运行中快照，普通主窗口应提示已启动，不能被漏掉。
            let existing = find_instance(
                &host.exe,
                Target::Main,
                Path::new(""),
                Snapshot {
                    parents: HashMap::new(),
                    clients,
                },
            );
            assert_eq!(existing.err().as_deref(), Some(MAIN_BUSY));
            timing(seen, start.elapsed(), age(handle).unwrap()).unwrap();
            samples.push(age(handle).unwrap());
            assert!(menu.arrivals(snapshot()).contains(&pending.pid));
            assert!(menu.recognize(temp.path(), pending.pid).is_none());
            assert!(
                restart(&original.process, || {
                    let line = command_line(pending.process.as_raw_handle()).unwrap();
                    assert_eq!(
                        super::super::managed_port(
                            &line,
                            crate::target::Target::Main,
                            Path::new("")
                        )
                        .unwrap(),
                        Some(super::super::Endpoint::Dynamic(id))
                    );
                    assert!(identity::matches(
                        pending.process.as_raw_handle(),
                        &host.exe
                    ));
                    Ok(())
                })
                .unwrap()
            );
        }
        samples.sort();
        eprintln!(
            "挂起接力 {} 轮，创建至核验完成 P50 {:?}，P95 {:?}，最大 {:?}",
            samples.len(),
            samples[14],
            samples[28],
            samples[29]
        );
    }

    #[test]
    fn brief_maintenance_contention_is_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = fs::File::create(dir.join("install.lock")).unwrap();
        file.lock().unwrap();
        assert_eq!(
            maintenance_guard(dir, Instant::now() - VALIDATION).unwrap_err(),
            "正在维护安装"
        );
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            drop(file);
        });
        let _guard = maintenance_guard(dir, Instant::now()).unwrap();
        release.join().unwrap();
    }

    #[test]
    fn quick_reopen_has_a_bounded_retry_budget() {
        let mut menu = StartMenu::default();
        let start = Instant::now();
        for n in 0..3 {
            let now = start + Duration::from_millis(n * 600);
            assert!(!menu.limited(now));
            menu.launches.push_back(now);
        }
        assert!(menu.limited(start + Duration::from_secs(9)));
        assert!(!menu.limited(start + BURST));
        menu.failed = Some(start + BURST);
        assert!(menu.limited(start + BURST + Duration::from_secs(9)));
        assert!(!menu.limited(start + BURST * 2));
    }

    #[test]
    fn quick_reopen_between_connection_checks_is_seen_once() {
        let mut menu = StartMenu::default();
        assert!(menu.arrivals(Some(HashSet::from([1, 42]))).is_empty());
        assert_eq!(menu.arrivals(Some(HashSet::from([1, 43]))), [43]);
        assert!(menu.arrivals(Some(HashSet::from([1, 43]))).is_empty());
        assert!(menu.arrivals(None).is_empty());
        assert_eq!(menu.arrivals(Some(HashSet::from([1, 44]))), [44]);
        assert!(menu.arrivals(Some(HashSet::from([1, 44]))).is_empty());
    }

    #[test]
    fn discovery_retries_only_new_pids_and_stops_when_gone() {
        let mut menu = StartMenu::default();
        assert!(menu.arrivals(None).is_empty());
        assert!(menu.arrivals(Some(HashSet::from([1, 2]))).is_empty());
        assert_eq!(menu.arrivals(Some(HashSet::from([1, 2, 3]))), [3]);
        assert!(menu.defer(3, Instant::now()));
        assert!(menu.arrivals(None).is_empty());
        assert_eq!(menu.arrivals(Some(HashSet::from([1, 2, 3]))), [3]);
        assert!(menu.arrivals(Some(HashSet::from([1, 2]))).is_empty());
        assert!(menu.deferred.is_empty());
        assert!(!menu.defer(3, Instant::now() - Duration::from_secs(1)));
        assert_eq!(menu.arrivals(Some(HashSet::from([1, 2, 3]))), [3]);
    }

    #[test]
    fn discovery_and_validation_have_separate_deadlines() {
        let ms = Duration::from_millis;
        assert!(timing(ms(470), ms(50), ms(520)).is_ok());
        assert_eq!(timing(ms(500), ms(1), ms(501)), Err("发现进程过晚"));
        for (seen, elapsed, now) in [(100, 400, 500), (100, 20, 900), (100, 1, 99)] {
            assert_eq!(timing(ms(seen), ms(elapsed), ms(now)), Err("核验超时"));
        }
    }

    #[test]
    fn decision_survives_connection_status_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(last_launch(dir).is_none());
        record(
            dir,
            Some(Duration::from_millis(73)),
            Duration::from_millis(8),
            "跳过 · 已有主实例",
        );
        fs::write(dir.join("status"), "等待 ChatGPT 启动").unwrap();
        assert!(
            last_launch(dir)
                .unwrap()
                .ends_with("发现 73 ms · 核验 8 ms · 跳过 · 已有主实例")
        );
        record(dir, None, Duration::ZERO, "跳过 · 无法核对创建时间");
        assert!(
            last_launch(dir)
                .unwrap()
                .ends_with("跳过 · 无法核对创建时间")
        );
    }

    #[test]
    fn bare_path_with_spaces_requires_the_entire_command_line() {
        let mut list = [client(1, 0, ""), client(42, 1, "")];
        for (line, expected) in [
            (EXE.to_owned(), true),
            (format!(r#"  "{EXE}" "#), true),
            (EXE.to_ascii_lowercase(), true),
            (format!("{EXE} --open-skydive"), false),
            (format!(r#""{EXE}" """#), false),
            (format!(r#""{EXE}" "codex://new""#), false),
            ("ChatGPT.exe".into(), false),
            (format!("\"{EXE}"), false),
        ] {
            assert_eq!(bare(&line, Path::new(EXE)), expected);
            list[1].command_line = Some(line);
            assert_eq!(eligible(&list, 42, 1, Path::new(EXE)).is_ok(), expected);
        }
    }

    #[test]
    fn only_bare_shell_launch_without_an_existing_main() {
        let check = |list: &[Client]| eligible(list, 42, 1, Path::new(EXE)).is_ok();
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
        let root = std::env::var("SystemRoot").unwrap();
        let mut ui = client(9, 1, "");
        ui.executable_path = Some(format!(
            r"{root}\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"
        ));
        list.push(ui);
        assert!(check(&list));
        list[2].executable_path = Some(r"C:\other\SearchHost.exe".into());
        assert!(!check(&list));
        list.pop();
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
        assert_eq!(
            eligible(&list, 42, 1, Path::new(EXE)),
            Err("渲染进程已启动")
        );
        list[2] = client(51, 42, "--type=crashpad-handler");
        list.push(client(52, 51, "--type=crashpad-handler"));
        assert!(check(&list));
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
    #[ignore = "仅在显式诊断时只读计时，不启动、连接或关闭真实客户端"]
    fn measure_shell_snapshot() {
        let mut shell = 0;
        // SAFETY: 仅读取系统外壳的进程编号。
        unsafe { GetWindowThreadProcessId(GetShellWindow(), &mut shell) };
        assert_ne!(shell, 0);
        let mut times = Vec::new();
        let mut reason = Ok(());
        for _ in 0..5 {
            let start = Instant::now();
            let host = locate().unwrap();
            let tree = capture(Some(shell)).unwrap();
            assert!(tree.clients.iter().any(|p| p.process_id == shell));
            let app = tree
                .clients
                .iter()
                .find(|p| {
                    p.executable_path
                        .as_deref()
                        .is_some_and(|s| identity::same_executable(Path::new(s), &host.exe))
                        && p.command_line
                            .as_deref()
                            .is_some_and(|line| bare(line, &host.exe))
                })
                .expect("需要已从原版图标普通启动的窗口");
            let h = open(app.process_id, 0).unwrap();
            assert!(identity::matches(h.as_raw_handle(), &host.exe));
            reason = eligible(&tree.clients, app.process_id, shell, &host.exe);
            times.push(start.elapsed().as_micros());
        }
        eprintln!("只读核验耗时（微秒）{times:?}，当前实例判定 {reason:?}");
        assert!(matches!(
            reason,
            Err("渲染进程已启动" | "检测到工作进程或其他版本")
        ));
    }

    #[test]
    fn idle_baseline_excludes_current_process() {
        let start = Instant::now();
        for _ in 0..100 {
            assert!(snapshot().unwrap().contains(&process::id()));
        }
        eprintln!("100 次进程编号采样耗时 {:?}", start.elapsed());
        let handle = open(process::id(), 0).unwrap();
        assert!(!identity::matches(handle.as_raw_handle(), Path::new(EXE)));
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
        assert!(age(handle.as_raw_handle()).is_some());
        let started = restart(&handle, || {
            fixture()
                .env(KEY, tmp.path())
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(started && original.wait().unwrap().success());
        let until = Instant::now() + Duration::from_secs(3);
        while !tmp.path().join("started").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(tmp.path().join("started")).unwrap(), b"1");
    }
}
