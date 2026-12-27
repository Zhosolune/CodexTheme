//! 面板、安装器和 Agent 共用的维护命令。所有目标路径均由本地安装位置推导。
use crate::{
    Result,
    deployment::{self, Bundle},
    links::SERVICE,
    release, storage,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

pub const WORKER: &str = "CodexTheme-Update.exe";

/// 命令行附加已有控制台，不打断重定向或新建窗口。
pub fn console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: 只在没有可用输出句柄时尝试附加父控制台。
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// 统一输出可管道读取的结果及退出码，调用错误也返回单个 JSON 对象。
pub fn report(command: &str, result: Result<Value>, json: bool) -> i32 {
    let code = match (&result, command) {
        (_, "usage") => 2,
        (Err(_), _) => 1,
        _ => 0,
    };
    let mut data = result.unwrap_or_else(|e| json!({"error":e}));
    data["command"] = json!(command);
    data["ok"] = json!(code == 0);
    data["version"] = json!(release::CURRENT);
    if json {
        println!("{data}")
    } else if let Some(msg) = data["error"].as_str() {
        println!("{msg}")
    } else {
        println!("{data:#}")
    }
    code
}

/// 维护开关独立于个人主题选择，原版联动在首次安装时开启。
pub fn set(dir: &Path, key: &str, on: bool) -> Result<()> {
    if !matches!(key, "safe-mode" | "auto-check" | "start-menu") || !dir.join("enabled").is_file() {
        return Err("请先安装或修复常驻服务。".into());
    }
    if key == "auto-check" && on && release::REPOSITORY.is_empty() {
        return Err("此构建未配置 GitHub 发布仓库。".into());
    }
    let path = dir.join(key);
    if on {
        storage::atomic_write(&path, b"1")
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
    .map_err(|_| "维护设置保存失败。".into())
}

/// 返回本地维护状态，不触发网络、旧版迁移或窗口探测。
pub fn status(root: &Path) -> Value {
    let folder = root.join(".local");
    let dir = folder.join("resident");
    json!({"installedVersion":deployment::installed_version(root),"safeMode":dir.join("safe-mode").is_file(),
        "installMode":deployment::Mode::read(root).ok().flatten(),
        "running":crate::registration::service_running(&dir),
        "login":crate::registration::login_matches(&root.join(SERVICE)).unwrap_or(false),
        "startMenu":fs::read(dir.join("start-menu")).is_ok_and(|v|v == b"1"),
        "legacyPending":crate::registration::pending(&dir),
        "lastLaunch":crate::windows::last_launch(&dir),
        "autoCheck":dir.join("auto-check").is_file(),"configured":!release::REPOSITORY.is_empty(),
        "backup":folder.join(deployment::BACKUP).is_file(),"lastUpdate":last(&dir)})
}

/// 仅返回最近一次后台更新的简短结果。
pub fn last(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join("last-update"))
        .ok()
        .map(|s| s.chars().take(300).collect())
}

/// 持有安装锁时检查本机的实际版本。只有确认过的目标才能在后台替换服务。
pub fn update(root: &Path, expected: Option<&str>) -> Result<Bundle> {
    let current = deployment::installed_version(root).ok_or("旧版本请先用完整安装包更新。")?;
    if !root.join(".local/installed").is_file()
        || !root.join(".local/resident/port").is_file()
        || !root.join(SERVICE).is_file()
    {
        return Err("请先用完整安装包安装或修复。".into());
    }
    let next = release::check(&current)?;
    let id = next.identity()?;
    if expected.is_some_and(|s| s != id) {
        return Err("发行信息已变化，请重新检查更新。".into());
    }
    let bundle = next.bundle(root)?;
    deployment::activate(root, &bundle, false, false)?;
    Ok(bundle)
}

/// 从当前本地服务派生工作进程。独立映像允许 Windows 在服务退出后替换原 EXE。
pub fn spawn(root: &Path, target: &release::Release) -> Result<std::process::Child> {
    let id = target.identity()?;
    let guard = deployment::lock(root)?;
    let folder = root.join(".local");
    let exe = folder.join(WORKER);
    let error = "无法启动更新程序，请使用离线安装包。";
    let bytes = fs::read(root.join(SERVICE)).map_err(|_| error)?;
    storage::atomic_write(&exe, &bytes).map_err(|_| error)?;
    let last = folder.join("resident/last-update");
    if last.is_file() {
        fs::remove_file(last).map_err(|_| error)?
    }
    drop(guard);
    Command::new(exe)
        .current_dir(&folder)
        .arg("--apply-update")
        .arg(id)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error.into())
}

/// 后台进程重新校验发行信息。结果跨服务重启保留，面板和 CLI 都可读取。
pub fn worker(folder: &Path, expected: &str) -> Result<()> {
    if folder.file_name().is_none_or(|v| v != ".local") || release::REPOSITORY.is_empty() {
        return Err("更新程序位置或发行来源无效。".into());
    }
    let root = folder.parent().ok_or("找不到安装目录。")?;
    let _guard = deployment::lock(root)?;
    let result = update(root, Some(expected));
    let message = match &result {
        Ok(bundle) => format!("已更新至 v{}。", bundle.version().unwrap_or_default()),
        Err(e) => format!("更新失败。{e}"),
    };
    storage::atomic_write(&folder.join("resident/last-update"), message.as_bytes())
        .map_err(|_| "更新结果写入失败。")?;
    result.map(drop)
}
