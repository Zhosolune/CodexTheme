// 常驻模式的安装、状态和还原。
use crate::{
    Result,
    changes::Changes,
    links::{self, Locations, SERVICE},
    windows,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

/// 检查当前目录的主题服务是否持有独占锁。
pub fn service_running(dir: &Path) -> bool {
    fs::File::options()
        .write(true)
        .open(dir.join("service.lock"))
        .is_ok_and(|file| matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)))
}

/// 状态查询不创建启动项，也不启动或连接客户端。
pub fn status(folder: &Path) -> Value {
    let dir = folder.join("resident");
    let installed = dir.join("enabled").is_file();
    let running = service_running(&dir);
    let label = if running {
        fs::read_to_string(dir.join("status")).unwrap_or("常驻服务启动中".into())
    } else if installed {
        "服务已停止，请点击修复".into()
    } else {
        "登录后自动应用主题".into()
    };
    json!({"enabled":installed,"running":running,"label":label,"recovery":dir.join("port").is_file()})
}

// 仅移除自己的自启入口。服务检测到标记消失，先清理样式，再主动退出。
fn uninstall(dir: &Path, places: &Locations, service: &Path, installation: u16) -> Result<()> {
    let enabled = dir.join("enabled");
    if enabled.exists() {
        fs::remove_file(enabled).map_err(|_| "无法关闭常驻服务。")?
    }
    for _ in 0..140 {
        if !service_running(dir) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if service_running(dir) {
        return Err("服务正在清理样式，请稍后重试。".into());
    }
    let startup = links::startup(dir, places, service, false, &mut Changes::default());
    links::restore(dir, places, installation)?;
    startup?;
    // 卸载后再次安装时，需要用户重新选择是否允许冷启动联动。
    match fs::remove_file(dir.join("start-menu")) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("无法清除原版图标联动设置，请重试卸载。".into()),
    }
    fs::remove_file(dir.join("port")).map_err(|_| "保留了还原记录，请重试。")?;
    Ok(())
}

/// 在安装器持有安装目录锁期间配置当前用户入口，失败由外层一起撤销文件和入口。
pub fn configure(
    folder: &Path,
    changes: Option<&mut Changes>,
    version: Option<&str>,
) -> Result<()> {
    let _com = links::Apartment::start()?;
    let places = Locations::current()?;
    let service = folder.parent().ok_or("找不到安装目录")?.join(SERVICE);
    let dir = folder.join("resident");
    fs::create_dir_all(&dir).map_err(|_| "无法写入服务目录。")?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("install.lock"))
        .map_err(|_| "无法打开安装锁。")?;
    lock.try_lock().map_err(|_| "另一项服务配置正在进行。")?;
    let record = dir.join("port");
    let fresh = !record.exists();
    let installation = if fresh {
        if changes.is_none() {
            return Ok(());
        }
        // 沿用旧记录格式便于回退。安装标识只用于匹配入口，不占用任何监听端口。
        49152 + (uuid::Uuid::new_v4().as_u128() as u16 % 16384)
    } else {
        fs::read_to_string(&record)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|v| *v != 0)
            .ok_or("服务配置损坏，已保留备份。")?
    };
    let Some(changes) = changes else {
        return uninstall(&dir, &places, &service, installation);
    };
    if fresh
        && places
            .startup
            .try_exists()
            .map_err(|_| "无法检查现有登录启动项。")?
    {
        return Err("已有同名登录启动项，请先核对所属程序。".into());
    }
    if !service.is_file() {
        return Err("缺少 CodexThemeService.exe，请重新安装 Codex Theme。".into());
    }
    let app = windows::locate()?;
    crate::release::compatible(&app.version)?;
    windows::checked_alias(&app.exe)?;
    let bytes = installation.to_string();
    changes.write(&record, bytes.as_bytes())?;
    let mode = if version
        .and_then(crate::release::version)
        .is_some_and(|v| v >= [0, 3, 0])
    {
        links::Mode::Install
    } else {
        links::Mode::Fixed
    };
    links::configure(&dir, &places, &app.exe, installation, mode, changes)?;
    links::startup(&dir, &places, &service, true, changes)?;
    changes.write(&dir.join("enabled"), bytes.as_bytes())?;
    launch(folder, true, version)
}

/// 恢复的旧版本可能没有窗口归属标记，仅要求持锁，不重复修改入口。
pub fn resume(folder: &Path) -> Result<()> {
    launch(folder, false, None)
}

// 新服务需持锁并写入新的会话标记，避免把初始化中途退出当作安装成功。
fn launch(folder: &Path, require_owner: bool, version: Option<&str>) -> Result<()> {
    let dir = folder.join("resident");
    let root = folder.parent().ok_or("无法定位安装目录")?;
    if service_running(&dir) {
        return if require_owner {
            Err("服务正在由其他进程启动。".into())
        } else {
            Ok(())
        };
    }
    let owner = dir.join("owner");
    let previous = fs::read_to_string(&owner).ok();
    let mut command = Command::new(root.join(SERVICE));
    // 常驻子进程不能持有 Agent 正在等待结束的 JSON 管道。
    command
        .current_dir(root)
        .env_remove("CODEX_THEME_HEALTH")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if version.is_some() {
        command.env("CODEX_THEME_HEALTH", "1");
    }
    let mut child = command.spawn().map_err(|_| "常驻程序无法启动。")?;
    for _ in 0..150 {
        if child.try_wait().is_ok_and(|v| v.is_some()) {
            return Err("常驻程序启动后退出。".into());
        }
        if service_running(&dir)
            && (!require_owner
                || fs::read_to_string(&owner).is_ok_and(|id| {
                    previous.as_ref() != Some(&id)
                        && uuid::Uuid::parse_str(&id).is_ok()
                        && version.is_none_or(|v| {
                            fs::read_to_string(dir.join("ready"))
                                .is_ok_and(|msg| msg == format!("{id} {v}"))
                        })
                }))
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    // 只收回本次安装启动的子进程，不影响其他服务或客户端。
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    Err("常驻服务未通过版本与启动验活。".into())
}
