// 常驻模式的安装、状态和还原。
use crate::{
    Result,
    changes::Changes,
    links::{self, SERVICE},
    login::Login,
    windows,
};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// 只在显式重启的暂停阶段存在，内容限定为即将退出的服务归属。
pub const RESTART_PLANS: &str = "restart-plans";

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
        "服务已停止，可在服务概览中启动。".into()
    } else {
        "登录后自动应用主题".into()
    };
    json!({"enabled":installed,"running":running,"label":label,"recovery":dir.join("port").is_file()})
}

// 迁移标记按安装标识隔离。只有旧版更新器启动新服务时才需要由服务补做迁移。
const MIGRATED: &str = "native-startup";
const PENDING: &str = "legacy-pending";

/// 旧入口被用户修改时保留原件和备份，由诊断提示核对。
pub fn pending(dir: &Path) -> bool {
    dir.join(PENDING).is_file()
}

/// 标记与端口记录一样仅保存安装标识，不作为网络端口。
pub fn migrated(dir: &Path, installation: u16) -> bool {
    fs::read_to_string(dir.join(MIGRATED)).is_ok_and(|s| s == installation.to_string())
}

// 登录项和历史入口在同一个安装事务中迁移，确认没有冲突后才移除旧登录链接。
fn configure_login(
    dir: &Path,
    installation: u16,
    login: Login,
    fresh: bool,
    changes: &mut Changes,
    restore: impl FnOnce(&mut Changes) -> Result<bool>,
) -> Result<()> {
    if dir.join("no-login").is_file() {
        changes.unregister(login)?;
    } else {
        changes.register(login)?;
    }
    let first = fresh || !migrated(dir, installation);
    if !fresh && (first || pending(dir)) {
        if restore(changes)? {
            changes.write(&dir.join(PENDING), b"1")?;
        } else {
            changes.remove(&dir.join(PENDING))?;
        }
    }
    if first || dir.join("start-menu").is_file() {
        // 旧版关闭时没有标记。首次迁移使用新的默认值，后续修复尊重用户的 off。
        changes.write(&dir.join("start-menu"), b"1")?;
        changes.write(&dir.join(MIGRATED), installation.to_string().as_bytes())?;
    }
    Ok(())
}

// 安装、显式修复和旧更新器的补迁移复用相同的归属校验。
fn configure_native(
    dir: &Path,
    service: &Path,
    installation: u16,
    fresh: bool,
    changes: &mut Changes,
) -> Result<()> {
    configure_login(
        dir,
        installation,
        Login::new(service)?,
        fresh,
        changes,
        |changes| links::migrate(dir, service, installation, changes),
    )
}

/// 旧在线更新器在验活之后才释放安装锁。仅正式交付的本版服务可补迁移，锁忙时让出。
pub fn complete_upgrade(folder: &Path, installation: u16) -> Result<bool> {
    let dir = folder.join("resident");
    let root = folder.parent().ok_or("无法定位安装目录。")?;
    let service = root.join(SERVICE);
    if std::env::current_exe().ok().as_ref() != Some(&service)
        || crate::deployment::installed_version(root).as_deref() != Some(crate::release::CURRENT)
    {
        return Err("安装版本不匹配，请使用新版安装器修复登录项。".into());
    }
    finish_upgrade(&dir, installation, |changes| {
        configure_native(&dir, &service, installation, false, changes)
    })
}

// 旧更新器也按 setup、install 的顺序持锁。先验活，再等它提交，避免与其失败回滚交错。
fn finish_upgrade(
    dir: &Path,
    installation: u16,
    migrate: impl FnOnce(&mut Changes) -> Result<()>,
) -> Result<bool> {
    let mut guards = Vec::new();
    for name in ["setup.lock", "install.lock"] {
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(name))
            .map_err(|_| "无法打开迁移锁。")?;
        match lock.try_lock() {
            Ok(()) => guards.push(lock),
            Err(fs::TryLockError::WouldBlock) => return Ok(false),
            Err(_) => return Err("无法锁定旧版启动配置。".into()),
        }
    }
    if migrated(dir, installation) {
        return Ok(true);
    }
    if !["port", "enabled"]
        .iter()
        .all(|name| fs::read_to_string(dir.join(name)).is_ok_and(|s| s == installation.to_string()))
    {
        return Err("安装标识已变化，已跳过旧入口迁移。".into());
    }
    let mut changes = Changes::default();
    if let Err(err) = migrate(&mut changes) {
        changes.rollback()?;
        return Err(err);
    }
    Ok(true)
}

/// 在同一事务内暂停服务。停止等待超时则交给调用方逆序还原启用标记。
pub(crate) fn suspend(dir: &Path, changes: &mut Changes) -> Result<()> {
    suspend_for_action(dir, changes, false)
}

pub(crate) fn suspend_for_action(dir: &Path, changes: &mut Changes, restart: bool) -> Result<()> {
    let marker = dir.join(RESTART_PLANS);
    if restart
        && let Ok(owner) = fs::read_to_string(dir.join("owner"))
        && uuid::Uuid::parse_str(&owner).is_ok()
    {
        changes.write(&marker, owner.as_bytes())?;
    } else {
        // 即便上次管理命令被中断，主动停服、升级或卸载也不能误用残留的重启请求。
        changes.remove(&marker)?;
    }
    changes.remove(&dir.join("enabled"))?;
    for _ in 0..140 {
        if !service_running(dir) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if service_running(dir) {
        return Err("服务正在清理样式，请稍后重试。".into());
    }
    changes.remove(&marker)
}

// 停服后只清理本安装的登录项。新装且无旧记录时无需访问 Shell。
fn uninstall(
    dir: &Path,
    service: &Path,
    installation: u16,
    login: Login,
    changes: &mut Changes,
) -> Result<()> {
    suspend(dir, changes)?;
    if !migrated(dir, installation) || pending(dir) {
        if links::migrate(dir, service, installation, changes)? {
            changes.write(&dir.join(PENDING), b"1")?;
        } else {
            changes.remove(&dir.join(PENDING))?;
        }
    }
    changes.remove(&dir.join("start-menu"))?;
    changes.remove(&dir.join(MIGRATED))?;
    changes.remove(&dir.join("port"))?;
    changes.remove(&dir.join("no-login"))?;
    changes.unregister(login)
}

/// 单独设置登录启动，不改变当前服务运行状态和图标联动。
pub(crate) fn set_login(root: &Path, on: bool, changes: &mut Changes) -> Result<()> {
    let login = Login::new(&root.join(SERVICE))?;
    let marker = root.join(".local/resident/no-login");
    if on {
        changes.register(login)?;
        changes.remove(&marker)
    } else {
        changes.unregister(login)?;
        changes.write(&marker, b"1")
    }
}

/// 只读核对当前用户 Run 项。
pub fn login_matches(service: &Path) -> Result<bool> {
    Login::new(service)?.matches()
}

/// 在安装器持有安装目录锁期间配置当前用户入口，失败由外层一起撤销文件和入口。
pub fn configure(
    folder: &Path,
    changes: &mut Changes,
    removing: bool,
    version: Option<&str>,
) -> Result<()> {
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
        if removing {
            suspend(&dir, changes)?;
            return changes.unregister(Login::new(&service)?);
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
    if removing {
        return uninstall(&dir, &service, installation, Login::new(&service)?, changes);
    }
    if !service.is_file() {
        return Err("缺少 CodexThemeService.exe，请重新安装 Codex Theme。".into());
    }
    check_client(folder.parent().ok_or("安装目录无效。")?)?;
    let bytes = installation.to_string();
    changes.write(&record, bytes.as_bytes())?;
    configure_native(&dir, &service, installation, fresh, changes)?;
    // 回退后的旧更新器可能再次接管入口，下次升级需重新迁移。
    if version
        .and_then(crate::release::version)
        .is_none_or(|v| v < [0, 4, 0])
    {
        changes.remove(&dir.join(MIGRATED))?;
    }
    changes.write(&dir.join("enabled"), bytes.as_bytes())?;
    #[cfg(test)]
    if crate::integration::test_host::path(folder.parent().unwrap()).is_some() {
        return Ok(());
    }
    launch(folder, true, version)
}

/// 在写入前和激活时复查宿主兼容性、商店来源与别名。
pub(crate) fn check_client(_root: &Path) -> Result<()> {
    #[cfg(test)]
    if crate::integration::test_host::path(_root).is_some() {
        return Ok(());
    }
    let app = windows::locate()?;
    crate::release::compatible(&app.version)?;
    windows::checked_alias(&app.exe)?;
    Ok(())
}

/// 恢复的旧版本可能没有窗口归属标记，仅要求持锁，不重复修改入口。
pub fn resume(folder: &Path) -> Result<()> {
    launch(folder, false, None)
}

// Stdio::null() 只替换子进程的标准流。Windows 还会复制可继承的原始管道句柄，
// 导致管理程序退出后，等待 JSON 结束的父进程仍被服务阻塞。
fn isolate_pipes() -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    // SAFETY: 仅取消本进程标准管道的隐式继承，不关闭句柄，管理程序仍可正常输出。
    unsafe {
        for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(stream);
            if !handle.is_null()
                && handle != INVALID_HANDLE_VALUE
                && GetFileType(handle) == FILE_TYPE_PIPE
                && SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) == 0
            {
                return Err("无法隔离管理程序的标准管道。".into());
            }
        }
    }
    Ok(())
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
    isolate_pipes()?;
    command
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login::tests::TestKey;

    #[test]
    fn old_updater_waits_for_both_locks_rechecks_identity_and_rolls_back() -> Result<()> {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let unexpected = |_: &mut Changes| -> Result<()> { panic!("不应迁移") };
        for name in ["setup.lock", "install.lock"] {
            let guard = fs::File::create(dir.join(name)).unwrap();
            guard.lock().unwrap();
            assert!(!finish_upgrade(dir, 18, unexpected)?);
        }
        fs::write(dir.join("port"), "18").unwrap();
        fs::write(dir.join("enabled"), "19").unwrap();
        assert!(finish_upgrade(dir, 18, unexpected).is_err());
        fs::write(dir.join("enabled"), "18").unwrap();
        let original = dir.join("desktop.original");
        fs::write(&original, b"original").unwrap();
        assert!(
            finish_upgrade(dir, 18, |changes| {
                changes.remove(&original)?;
                changes.write(&dir.join(MIGRATED), b"18")?;
                Err("模拟迁移中断".into())
            })
            .is_err()
        );
        assert_eq!(fs::read(&original).unwrap(), b"original");
        assert!(!migrated(dir, 18));
        assert!(finish_upgrade(dir, 18, |changes| changes.write(&dir.join(MIGRATED), b"18"))?);
        assert!(finish_upgrade(dir, 18, unexpected)?);
        Ok(())
    }

    #[test]
    #[ignore = "需允许创建随机易失测试键，不使用真实登录项和系统快捷方式"]
    fn volatile_login_full_lifecycle() -> Result<()> {
        let key = TestKey::create();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let service = dir.join(SERVICE);
        let login = || key.login(&service);
        let unexpected = |_: &mut Changes| -> Result<bool> { panic!("不应读写快捷方式") };
        let active = dir.join("start-menu");
        let profile = dir.join("choice");
        fs::write(&profile, b"user").unwrap();
        for name in ["enabled", "port"] {
            fs::write(dir.join(name), b"18").unwrap();
        }
        let mut install = Changes::default();
        configure_login(dir, 18, login(), true, &mut install, unexpected)?;
        assert!(login().matches()? && migrated(dir, 18));
        assert_eq!(fs::read(&active).unwrap(), b"1");
        install.rollback()?;
        assert!(!login().matches()? && !migrated(dir, 18) && !active.exists());
        // 旧更新器留有冲突时只记录一次。修复成功后不再读取旧入口，保留显式关闭。
        assert!(finish_upgrade(dir, 18, |changes| configure_login(
            dir,
            18,
            login(),
            false,
            changes,
            |_| Ok(true)
        ))?);
        assert!(pending(dir) && login().matches()? && migrated(dir, 18));
        crate::maintenance::set(dir, "start-menu", false)?;
        configure_login(dir, 18, login(), false, &mut Changes::default(), |_| {
            Ok(false)
        })?;
        assert!(!pending(dir) && !active.exists());
        configure_login(dir, 18, login(), false, &mut Changes::default(), unexpected)?;
        assert!(!active.exists());
        uninstall(dir, &service, 18, login(), &mut Changes::default())?;
        assert!(!login().matches()? && !migrated(dir, 18));
        assert!(!dir.join("enabled").exists() && !dir.join("port").exists());
        assert_eq!(fs::read(profile).unwrap(), b"user");
        Ok(())
    }
}
