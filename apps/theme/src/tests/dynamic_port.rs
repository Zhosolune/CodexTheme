//! 仅显式执行。在不可见桌面和独立配置中验证动态端口、正式样式和更新器。
use crate::{cdp, windows};
use std::{
    env, fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::{ERROR_SHARING_VIOLATION, GENERIC_ALL, WAIT_TIMEOUT};
use windows_sys::Win32::System::{
    JobObjects::*,
    StationsAndDesktops::{CloseDesktop, CreateDesktopW, HDESK},
    Threading::*,
};

struct Desktop(HDESK);
impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: 本测试独占此桌面，未切换任何线程的桌面。
        unsafe { CloseDesktop(self.0) };
    }
}

// 不继承日常应用配置、凭据或代理，显式指定 Chromium 与宿主各自使用的路径。
fn environment(root: &Path, profile: &Path) -> Vec<u16> {
    let mut vars = std::collections::BTreeMap::new();
    for key in [
        "SystemRoot",
        "WINDIR",
        "PATH",
        "ComSpec",
        "SystemDrive",
        "ProgramFiles",
        "ProgramData",
        "ProgramFiles(x86)",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "PATHEXT",
        "ALLUSERSPROFILE",
        "USERNAME",
        "COMPUTERNAME",
    ] {
        if let Ok(v) = env::var(key) {
            vars.insert(key.to_ascii_uppercase(), v);
        }
    }
    for key in ["USERPROFILE", "HOME", "TEMP", "TMP"] {
        vars.insert(key.into(), root.display().to_string());
    }
    for (key, sub) in [("APPDATA", "Roaming"), ("LOCALAPPDATA", "Local")] {
        let path = root.join("AppData").join(sub);
        fs::create_dir_all(&path).unwrap();
        vars.insert(key.into(), path.display().to_string());
    }
    vars.insert("CODEX_HOME".into(), root.join("home").display().to_string());

    vars.insert(
        "CODEX_ELECTRON_USER_DATA_PATH".into(),
        profile.display().to_string(),
    );
    vars.into_iter()
        .map(|(k, v)| format!("{k}={v}\0"))
        .collect::<String>()
        .encode_utf16()
        .chain([0])
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Port,
    Updater,
    StageZero,
    Hub,
    Recovery,
    Watch,
}

// 子进程加入独立作业前保持挂起，测试异常时关闭作业句柄也会回收本轮的进程树。
fn probe(host: &windows::Installation, root: &Path, scenario: Scenario) {
    let online = scenario == Scenario::Updater;
    let profile = root.join("profile");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(root.join("home")).unwrap();
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut name = wide(&format!("ThemeProbe-{}", uuid::Uuid::new_v4()));
    let alias = windows::checked_alias(&host.exe).unwrap();
    let exe = wide(alias.to_str().unwrap());
    let cwd = wide(host.exe.parent().unwrap().to_str().unwrap());
    let env = environment(root, &profile);
    let network = if online {
        format!(r#""--log-net-log={}""#, root.join("netlog.json").display())
    } else {
        r#"--disable-background-networking --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE localhost""#.to_string()
    };
    const INSTALLATION: u16 = 43123;
    let launch_args = crate::links::arguments(INSTALLATION);
    let mut args = wide(&format!(
        r#""{}" "--user-data-dir={}" {launch_args} --no-first-run {network}"#,
        alias.display(),
        profile.display()
    ));
    let mut info = PROCESS_INFORMATION::default();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: name.as_mut_ptr(),
        ..Default::default()
    };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: 启动参数和环境块均由本函数持有，不继承句柄，所有权只交给本轮的资源守卫。
    let (_desktop, job, process) = unsafe {
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
        assert!(
            !desktop.is_null(),
            "创建独立桌面失败 {}",
            io::Error::last_os_error()
        );
        let desktop = Desktop(desktop);
        let j = CreateJobObjectW(null(), null());
        assert!(!j.is_null());
        let job = OwnedHandle::from_raw_handle(j);
        assert_ne!(
            SetInformationJobObject(
                j,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32
            ),
            0
        );
        assert_ne!(
            CreateProcessW(
                exe.as_ptr(),
                args.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                cwd.as_ptr(),
                &startup,
                &mut info
            ),
            0,
            "启动隔离宿主失败 {}",
            io::Error::last_os_error()
        );
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        let _thread = OwnedHandle::from_raw_handle(info.hThread);
        if AssignProcessToJobObject(j, info.hProcess) == 0 {
            TerminateProcess(info.hProcess, 1);
            panic!("无法隔离本轮子进程");
        }
        assert!(
            windows::Instance::attach(info.dwProcessId, 0)
                .unwrap()
                .packaged(&host.exe)
        );
        assert_ne!(ResumeThread(info.hThread), u32::MAX);
        (desktop, job, process)
    };
    let start = Instant::now();
    let owner = uuid::Uuid::new_v4().to_string();
    let mut active = None;
    let mut published = None;
    let mut verified = false;
    let mut pages = 0;
    while start.elapsed() < Duration::from_secs(15) {
        // SAFETY: 只查询本轮创建的进程。
        if unsafe { WaitForSingleObject(process.as_raw_handle(), 50) } != WAIT_TIMEOUT {
            let mut code = 0;
            // SAFETY: 仅查询本轮测试子进程的退出码。
            unsafe {
                GetExitCodeProcess(process.as_raw_handle(), &mut code);
            }
            eprintln!("隔离宿主退出 {code:#x}");
            break;
        }
        let Ok(raw) = fs::read_to_string(profile.join("DevToolsActivePort")) else {
            continue;
        };
        let mut lines = raw.lines();
        let Some(port) = lines
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
        else {
            continue;
        };
        if !lines
            .next()
            .is_some_and(|s| s.starts_with("/devtools/browser/"))
        {
            continue;
        }
        published.get_or_insert(start.elapsed());
        let Ok(client) = windows::Instance::dynamic(info.dwProcessId, INSTALLATION, &host.exe)
        else {
            continue;
        };
        assert_eq!(
            client.port, port,
            "Windows 监听表须与独立实例公布的端口一致"
        );
        assert!(client.belongs_to(INSTALLATION) && !client.belongs_to(INSTALLATION + 1));
        assert!(client.packaged(&host.exe));
        if !client.verified().unwrap() {
            continue;
        }
        verified = true;
        let ids = cdp::targets(&client, None).unwrap_or_default();
        // 仅核对测试页面的文档状态，既不读取内容也不写入样式。
        pages = cdp::send(
            &client,
            &ids,
            "document.readyState === 'complete'".into(),
            true,
        )
        .unwrap_or_default()
        .into_iter()
        .filter(|v| matches!(v, Ok(serde_json::Value::Bool(true))))
        .count();
        if pages > 0 {
            active = Some(client);
            break;
        }
    }
    let client = active.expect("独立窗口未就绪");
    let dir = root.join("resident");
    let mut harness =
        crate::service::managed::Harness::new(client, &dir, &owner, INSTALLATION).unwrap();
    harness.verify_theme().unwrap();
    eprintln!("正式样式验证通过 · {pages} 个应用窗口 · theme");
    if scenario == Scenario::Recovery {
        for expire in [false, true] {
            let port = harness.host().port;
            // 不发送撤销指令，制造控制连接丢失。仅重连本轮持有的作业主进程。
            drop(harness);
            let start = Instant::now();
            let client =
                windows::Instance::dynamic(info.dwProcessId, INSTALLATION, &host.exe).unwrap();
            assert_eq!(port, client.port);
            let ids = crate::service::pages(&client).unwrap();
            assert_eq!(ids.len(), 1);
            let state = || {
                let script = "(()=>{const c=getComputedStyle(document.documentElement);return ['--codex-theme-ready','--codex-theme-mode','--codex-theme-owner'].map(k=>c.getPropertyValue(k).trim())})()";
                cdp::send(&client, &ids, script.into(), true)
                    .unwrap()
                    .remove(0)
                    .unwrap()
            };
            assert_eq!(state()[1], "theme");
            if expire {
                while state()[0] == "1" && start.elapsed() < Duration::from_secs(70) {
                    std::thread::sleep(Duration::from_millis(400));
                }
                assert_eq!(state(), serde_json::json!(["", "", ""]));
                assert!(crate::diagnostics::probe(&client, &dir, INSTALLATION).is_err());
                eprintln!("断连自清与独立拒绝验活通过，耗时 {:?}", start.elapsed());
            }
            let reconnect = Instant::now();
            harness =
                crate::service::managed::Harness::new(client, &dir, &owner, INSTALLATION).unwrap();
            harness.verify_theme().unwrap();
            eprintln!(
                "重建持久连接通过，过期 {expire}，耗时 {:?}",
                reconnect.elapsed()
            );
        }
    }
    if scenario == Scenario::StageZero {
        test_worlds(&mut harness, &owner, &host.version);
    }
    if online {
        let mut previous = Vec::new();
        let mut renewal = Instant::now();
        loop {
            if renewal.elapsed() >= Duration::from_secs(3) {
                harness.verify_theme().unwrap();
                renewal = Instant::now();
            }
            let mut events = Vec::new();
            inspect_updates(root, &mut events);
            events.sort_unstable();
            events.dedup();
            let response = manifest_response(root);
            if events != previous {
                eprintln!("隔离更新事件 {events:?}");
                previous = events.clone();
            }
            assert!(!events.contains(&"初始化失败"));
            if events.contains(&"发现更新")
                || events.contains(&"没有适用更新")
                || response && !events.contains(&"清单无效") && !events.contains(&"检查失败")
            {
                eprintln!(
                    "官方更新清单 HTTP 成功 {response}，耗时 {:?}",
                    start.elapsed()
                );
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(360)
                    && unsafe { WaitForSingleObject(process.as_raw_handle(), 1000) }
                        == WAIT_TIMEOUT,
                "未取得有效更新检查结果"
            );
        }
    }
    assert!(harness.host().packaged(&host.exe));
    harness.verify_theme().unwrap();
    harness.close().unwrap();
    if scenario == Scenario::Watch {
        let seconds = env::var("THEME_STORE_OBSERVE_SECONDS")
            .ok()
            .map(|v| v.parse::<u64>().unwrap())
            .unwrap_or(15);
        assert!((10..=240).contains(&seconds));
        let client = windows::Instance::dynamic(info.dwProcessId, INSTALLATION, &host.exe).unwrap();
        crate::service::managed::observe_store(client, &dir, INSTALLATION, seconds);
    }
    drop(job);
    // SAFETY: 等待本轮进程释放临时目录，禁止按进程名清理。
    unsafe {
        WaitForSingleObject(process.as_raw_handle(), 3000);
    }
    eprintln!(
        "宿主 {} · 发布端口 {published:?} · 回环归属 {verified} · 应用页 {pages}",
        host.version
    );
    assert!(verified && pages > 0);
}

#[test]
#[ignore = "显式验证 Store 版的独立测试实例，不使用日常配置"]
fn isolated_store_port() {
    isolated(Scenario::Port);
}

#[test]
#[ignore = "仅在本轮离线独立 Store 文档复跑阶段 0 合成回放"]
fn isolated_store_stage_zero() {
    isolated(Scenario::StageZero);
}

#[test]
#[ignore = "仅在离线独立桌面通过 Rust Hub 挂载与撤销正式主题"]
fn isolated_store_hub() {
    isolated(Scenario::Hub);
}

#[test]
#[ignore = "仅观测离线独立 Store 实例，测试自身不触发系统睡眠"]
fn isolated_store_watch() {
    isolated(Scenario::Watch);
}

#[test]
#[ignore = "独立 Store 实例的主动断开与过期回收"]
fn isolated_store_recovery() {
    isolated(Scenario::Recovery);
}

// 只把本轮核验过的端口、目标与归属经匿名管道交给测试驱动。长时计量期间维持原服务续期。
fn test_worlds(harness: &mut crate::service::managed::Harness<'_>, owner: &str, version: &str) {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let client = harness.host();
    let port = client.port;
    let ids = crate::service::pages(client).unwrap();
    assert_eq!(ids.len(), 1, "阶段 0 仅接受唯一的独立窗口");
    let mut driver = Command::new("node");
    driver
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["tests/stage-zero.mjs", "--store"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped());
    if let Some(path) = env::var_os("THEME_STAGE_ZERO_REPORT") {
        driver.arg("--timing").arg(path);
    }
    if let Some(path) = env::var_os("THEME_FONT_REPORT") {
        driver.arg("--fonts").arg(path);
    }
    let mut child = driver.spawn().unwrap();
    let status = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let input =
            serde_json::json!({"port":port,"id":ids[0],"storeOwner":owner,"hostVersion":version});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        let start = Instant::now();
        let mut renewal = start;
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "隔离世界检查失败");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(180), "测试驱动超时");
            if renewal.elapsed() >= Duration::from_secs(3) {
                harness.verify_theme().unwrap();
                renewal = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }));
    if let Err(error) = status {
        let _ = child.kill();
        let _ = child.wait();
        std::panic::resume_unwind(error);
    }
}

// 只检查本轮隔离目录中的官方更新器事件，不读取个人数据或输出日志原文。
fn inspect_updates(dir: &Path, events: &mut Vec<&'static str>) {
    // Chromium 会在枚举期间移除短命目录，下一轮继续读取仍存在的日志。
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            inspect_updates(&path, events)
        } else if kind.is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("codex-desktop-")
            && path.extension().is_some_and(|e| e == "log")
        {
            let content = fs::read_to_string(path).unwrap_or_default();
            for line in content.lines() {
                for (marker, label) in [
                    ("in_app_updates_policy_wait_started", "策略等待"),
                    ("in_app_updates_policy_timeout", "策略等待结束"),
                    ("in_app_updates_policy_latch", "策略已返回"),
                    ("Updater unavailable after init.", "初始化失败"),
                    ("Failed to set up updater", "初始化失败"),
                    ("Windows release marker unavailable", "清单无效"),
                    ("Windows Store discovery unavailable", "商店未响应"),
                    ("Windows update check failed", "检查失败"),
                ] {
                    if line.contains(marker) {
                        events.push(label);
                    }
                }
                if line.contains("Windows update eligibility") {
                    if line.contains("hasUpdate=false") {
                        events.push("没有适用更新")
                    }
                    if line.contains("hasUpdate=true") {
                        events.push("发现更新")
                    }
                }
            }
        }
    }
}

// 仅关联官方清单的 URL_REQUEST 和本轮 HTTP 响应，不输出网络日志或其他请求。
fn manifest_response(root: &Path) -> bool {
    let Ok(text) = fs::read_to_string(root.join("netlog.json")) else {
        return false;
    };
    let mut ids = std::collections::HashSet::new();
    for line in text
        .lines()
        .filter(|l| l.contains("windows-store-update.json") || l.contains("HTTP/"))
    {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line.trim_end_matches(','))
        else {
            continue;
        };
        let Some(id) = event["source"]["id"].as_u64() else {
            continue;
        };
        if event["params"]["url"]
            == "https://persistent.oaistatic.com/codex-app-prod/windows-store-update.json"
        {
            ids.insert(id);
        }
        if ids.contains(&id)
            && event["params"]["headers"].as_array().is_some_and(|h| {
                h.iter().any(|v| {
                    v.as_str()
                        .is_some_and(|s| s.starts_with("HTTP/") && s.contains(" 200"))
                })
            })
        {
            return true;
        }
    }
    false
}
#[test]
#[ignore = "显式联网核对独立实例的官方更新器，不调用安装或重启"]
fn isolated_store_updater() {
    isolated(Scenario::Updater);
}

// 每轮都使用新配置，异常时同样清理。
fn isolated(scenario: Scenario) {
    let host = windows::locate().unwrap();
    let root = tempfile::Builder::new()
        .prefix("theme-port-")
        .tempdir()
        .unwrap();
    eprintln!("独立测试目录 {}", root.path().display());
    let result = std::panic::catch_unwind(|| {
        for round in 1..=if scenario == Scenario::Port { 3 } else { 1 } {
            let dir = root.path().join(round.to_string());
            fs::create_dir(&dir).unwrap();
            probe(&host, &dir, scenario);
        }
    });
    // 隔离桌面的输入法可能在宿主退出后继续占用临时日志。只等待共享冲突，不结束外部进程。
    let path = root.keep();
    let deadline = Instant::now() + Duration::from_secs(210);
    loop {
        match fs::remove_dir_all(&path) {
            Ok(()) => break,
            Err(e)
                if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => panic!("无法清理独立测试目录 {}：{e}", path.display()),
        }
    }
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
