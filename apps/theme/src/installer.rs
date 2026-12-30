//! 安装包、管理器与本机 CLI 的统一动作。所有写操作持有同一把安装锁。
use crate::{
    Result,
    changes::Changes,
    deployment::{self, Bundle, CLI, FILES, MANAGER, Mode},
    integration,
    links::SERVICE,
    maintenance, registration, release,
};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

/// 老版就地维护沿用其服务目录，新装使用当前用户目录。
pub fn location() -> Result<PathBuf> {
    let exe = env::current_exe().map_err(|_| "无法定位安装程序。")?;
    let mut dir = exe.parent().ok_or("安装路径无效。")?;
    if dir.ends_with("dist")
        && let Some(parent) = dir.parent()
        && parent.join("apps/theme/Cargo.toml").is_file()
    {
        dir = parent;
    }
    if dir.join(".local/resident/port").is_file() && dir.join(SERVICE).is_file() {
        return Ok(dir.to_owned());
    }
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    choose_root(
        integration::registered_root(&user)?,
        env::var_os("LOCALAPPDATA").map(PathBuf::from),
        env::var_os("CODEX_HOME").map(PathBuf::from),
        env::home_dir(),
    )
}

// 优先维护已登记位置及旧版固定位置。仅新装解析 CODEX_HOME，不从工作目录猜测相对路径。
fn choose_root(
    registered: Option<PathBuf>,
    local: Option<PathBuf>,
    codex: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Result<PathBuf> {
    let old = local
        .filter(|p| p.is_absolute())
        .map(|p| p.join("Programs/CodexTheme"));
    for path in [registered, old].into_iter().flatten() {
        if installed(&path) {
            return Ok(path);
        }
    }
    let base = match codex.filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => p,
        None => home.ok_or("找不到用户目录。")?.join(".codex"),
    };
    if !base.is_absolute()
        || base
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("请为 CODEX_HOME 指定不含上级跳转的绝对路径。".into());
    }
    Ok(base.join("codex-theme"))
}

/// 检查本地安装标记，不启动客户端或服务。
pub fn installed(root: &Path) -> bool {
    root.join(".local/resident/port").is_file() || root.join(".local/installed").is_file()
}

/// 由安装器和已安装的管理入口共享，模式只适用于安装或显式转换。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Install(Option<Mode>),
    Repair,
    Rollback,
    Update,
    Uninstall,
    Start,
    Stop,
    Restart,
    Login(bool),
    Link(bool),
    Safe(bool),
    AutoCheck(bool),
}

impl Action {
    /// 所有参数严格匹配，避免拼错模式时自动安装另一种版本。
    pub fn parse(args: &[OsString], setup: bool) -> Option<Self> {
        let name = args.first()?.to_str()?;
        let arg = args.get(1).map(|s| s.to_str().unwrap_or(""));
        if args.len() > 2 {
            return None;
        }
        Some(match (name, arg) {
            ("install", None) if setup => Self::Install(None),
            ("install", Some("--full")) if setup => Self::Install(Some(Mode::Full)),
            ("install", Some("--service-only")) if setup => Self::Install(Some(Mode::ServiceOnly)),
            ("repair", None) => Self::Repair,
            ("uninstall", None) => Self::Uninstall,
            ("rollback", None) => Self::Rollback,
            ("update", None) if setup => Self::Update,
            ("start", None) => Self::Start,
            ("stop", None) => Self::Stop,
            ("restart", None) => Self::Restart,
            ("login", Some(v @ ("on" | "off"))) => Self::Login(v == "on"),
            ("start-menu", Some(v @ ("on" | "off"))) => Self::Link(v == "on"),
            ("safe-mode", Some(v @ ("on" | "off"))) => Self::Safe(v == "on"),
            _ => return None,
        })
    }
}

// 操作失败时先还原文件、注册表，再恢复本来正在运行的服务。
fn transaction(root: &Path, apply: impl FnOnce(&mut Changes) -> Result<()>) -> Result<()> {
    let folder = root.join(".local");
    let dir = folder.join("resident");
    let running = registration::service_running(&dir);
    let mut changes = Changes::default();
    if let Err(e) = apply(&mut changes) {
        changes.rollback().map_err(|why| format!("{e} {why}"))?;
        if running && dir.join("enabled").is_file() && !registration::service_running(&dir) {
            registration::resume(&folder).map_err(|why| format!("{e} 恢复服务失败。{why}"))?;
        }
        return Err(e);
    }
    Ok(())
}

fn remove(root: &Path, mode: Option<Mode>) -> Result<()> {
    let folder = root.join(".local");
    let owned = deployment::owned(root)?;
    let notify = root.join(".local/path-owned").is_file();
    transaction(root, |changes| {
        registration::configure(&folder, changes, true, None)?;
        if mode.is_some() {
            integration::sync(root, mode == Some(Mode::Full), None, None, changes)?;
            // 最后移除自己的可执行文件，防止中途失败后失去入口。
            for &name in owned.iter().filter(|&&name| name != CLI && name != MANAGER) {
                changes.remove(&root.join(name))?;
            }
            changes.remove(&folder.join("installed"))?;
        }
        for name in [
            "version",
            deployment::BACKUP,
            deployment::REPAIR,
            maintenance::WORKER,
            "resident/last-update",
            "resident/latest-release.json",
        ] {
            changes.remove(&folder.join(name))?;
        }
        let current = env::current_exe().ok();
        let mut tools = [MANAGER, CLI];
        tools.sort_by_key(|n| Some(root.join(n)) == current);
        for name in tools {
            if owned.contains(&name) {
                changes.remove(&root.join(name))?;
            }
        }
        Ok(())
    })?;
    if notify {
        integration::notify_environment();
    }
    Ok(())
}

fn service_action(root: &Path, action: Action) -> Result<()> {
    let folder = root.join(".local");
    let dir = folder.join("resident");
    transaction(root, |changes| match action {
        Action::Login(on) => registration::set_login(root, on, changes),
        Action::Link(on) => maintenance::set(&dir, "start-menu", on),
        Action::Safe(on) => maintenance::set(&dir, "safe-mode", on),
        Action::AutoCheck(on) => maintenance::set(&dir, "auto-check", on),
        Action::Start | Action::Stop | Action::Restart => {
            // 停止只影响本次登录。还原 enabled 后下次登录仍遵循用户设置。
            if action != Action::Start {
                let enabled =
                    fs::read(dir.join("enabled")).map_err(|_| "缺少服务启用记录，请修复安装。")?;
                registration::suspend_for_action(&dir, changes, action == Action::Restart)?;
                changes.write(&dir.join("enabled"), &enabled)?;
            }
            if action != Action::Stop {
                registration::resume(&folder)?;
            }
            Ok(())
        }
        _ => Err("不支持的服务操作。".into()),
    })
}

/// 交互安装明确指定完整模式。无参数的旧 CLI install 继续仅部署服务。
pub fn execute(root: &Path, action: Action, payload: Option<&[u8]>) -> Result<Value> {
    use Action::*;
    let folder = root.join(".local");
    let dir = folder.join("resident");
    if !matches!(action, Install(_)) && !installed(root) {
        return Err("未找到此目录的安装记录。".into());
    }
    let _guard = deployment::lock(root)?;
    let mode = Mode::read(root)?;
    let exists = installed(root);
    let legacy = exists && mode.is_none();
    let old = deployment::installed_version(root);
    if let Install(request) = action {
        if legacy {
            return Err("此处为旧版就地服务。请用 repair 维护，或卸载旧服务后再重新安装。".into());
        }
        if exists && (request.is_none() || request == mode) {
            return Err("已安装，请使用修复或显式指定另一种安装模式。".into());
        }
        if !exists && FILES.iter().any(|name| root.join(name).exists()) {
            return Err("安装目录已有同名文件，已停止操作。".into());
        }
    } else if !exists {
        return Err("安装状态已经变化。".into());
    }
    let next = match action {
        Uninstall => {
            remove(root, mode)?;
            return Ok(
                json!({"installedVersion":null,"installMode":null,"legacyPending":registration::pending(&dir)}),
            );
        }
        Update => maintenance::update(root, None)?,
        Rollback => {
            let backup = deployment::previous(root, legacy)?;
            deployment::activate(root, &backup, legacy, true)?;
            backup
        }
        Repair if payload.is_none() && mode != Some(Mode::Full) => {
            if !deployment::owned(root)?
                .iter()
                .all(|n| root.join(n).is_file())
            {
                return Err("程序文件缺失，请运行完整安装包的 repair 命令修复。".into());
            }
            transaction(root, |changes| {
                registration::suspend(&dir, changes)?;
                if !legacy {
                    integration::sync(root, false, mode, old.as_deref(), changes)?;
                }
                registration::configure(&folder, changes, false, old.as_deref())
            })?;
            return Ok(maintenance::status(root));
        }
        Install(_) | Repair => {
            if old.as_deref().and_then(release::version) > release::version(release::CURRENT) {
                return Err("安装包早于当前版本，请使用新版安装包或执行 rollback。".into());
            }
            let target = match action {
                Install(request) => request,
                _ => mode,
            }
            .unwrap_or(Mode::ServiceOnly);
            let package = match payload {
                Some(bytes) => Bundle::embedded(bytes)?.select(target)?,
                None => Bundle::local_repair(root)?,
            };
            deployment::activate(root, &package, legacy, false)?;
            package
        }
        _ => {
            service_action(root, action)?;
            return Ok(maintenance::status(root));
        }
    };
    Ok(
        json!({"previousVersion":old,"installedVersion":next.version(),"installMode":Mode::read(root)?,"backup":folder.join(deployment::BACKUP).is_file(),"legacyPending":registration::pending(&dir)}),
    )
}

/// 调用安装目录内的只读诊断，不经 Shell，不传递页面提供的参数或可执行路径。
pub fn diagnose(root: &Path, verify: bool) -> Result<Value> {
    let output = Command::new(root.join(SERVICE))
        .creation_flags(0x08000000)
        .args([if verify { "verify" } else { "doctor" }, "--json"])
        .output()
        .map_err(|_| "无法执行诊断，请检查服务文件。")?;
    let report: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "未收到有效的诊断报告。")?;
    if !report["checks"].is_array() {
        return Err("服务未返回检查项目。".into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_roots() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().to_owned();
        let custom = home.join("工作 目录");
        assert_eq!(
            choose_root(None, None, None, Some(home.clone())).unwrap(),
            home.join(".codex/codex-theme")
        );
        assert_eq!(
            choose_root(None, None, Some(custom.clone()), None).unwrap(),
            custom.join("codex-theme")
        );
        assert!(choose_root(None, None, Some("relative".into()), None).is_err());
        let old = home.join("Programs/CodexTheme");
        fs::create_dir_all(old.join(".local/resident")).unwrap();
        fs::write(old.join(".local/resident/port"), b"44000").unwrap();
        assert_eq!(
            choose_root(None, Some(home.clone()), Some(custom.clone()), None).unwrap(),
            old
        );
        let pinned = custom.join("codex-theme");
        fs::create_dir_all(pinned.join(".local")).unwrap();
        fs::write(pinned.join(".local/installed"), b"service-only").unwrap();
        assert_eq!(
            choose_root(Some(pinned.clone()), Some(home), None, None).unwrap(),
            pinned
        );
    }

    #[test]
    fn parse_commands_without_fallback() {
        let parse = |s: &str, setup| {
            Action::parse(
                &s.split_whitespace().map(OsString::from).collect::<Vec<_>>(),
                setup,
            )
        };
        assert_eq!(parse("install", true), Some(Action::Install(None)));
        assert_eq!(
            parse("install --full", true),
            Some(Action::Install(Some(Mode::Full)))
        );
        assert_eq!(
            parse("install --service-only", true),
            Some(Action::Install(Some(Mode::ServiceOnly)))
        );
        for s in [
            "install --service-only --full",
            "uninstall --service-only",
            "install --gui",
            "repair --full",
            "update --full",
            "stop on",
        ] {
            assert!(parse(s, true).is_none(), "{s}");
        }
        assert!(parse("install --full", false).is_none());
        assert_eq!(parse("uninstall", false), Some(Action::Uninstall));
    }
}
