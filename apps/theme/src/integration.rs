//! 当前用户的命令入口与 Windows 卸载记录。只处理本次安装拥有的项目。
use crate::{
    Result,
    changes::Changes,
    deployment::{CLI, MANAGER, Mode},
    links,
};
use std::{io, path::Path};
use winreg::{
    RegKey, RegValue,
    enums::*,
    types::{FromRegValue, ToRegValue},
};

const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CodexTheme";
const ENV: &str = "Environment";
const ERROR: &str = "无法更新当前用户的 Windows 应用或命令行入口。";
const PATH_MARK: &str = ".local/path-owned";
type Raw = RegValue<'static>;

// 测试只在随机易失键下创建子项，普通安装必须持久化。
fn create(parent: &RegKey, path: &str) -> Result<(RegKey, RegDisposition)> {
    let options = if cfg!(test) {
        REG_OPTION_VOLATILE
    } else {
        REG_OPTION_NON_VOLATILE
    };
    parent
        .create_subkey_with_options_flags(path, options, KEY_READ | KEY_WRITE)
        .map_err(|_| ERROR.into())
}

fn read(key: &RegKey, name: &str) -> Result<Option<Raw>> {
    match key.get_raw_value(name) {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ERROR.into()),
    }
}

fn raw(value: impl ToRegValue) -> Raw {
    let value = value.to_reg_value();
    Raw {
        vtype: value.vtype,
        bytes: value.bytes.into_owned().into(),
    }
}

fn write(key: &RegKey, name: &str, value: Option<&Raw>) -> Result<()> {
    match value {
        Some(value) => key.set_raw_value(name, value),
        None => key.delete_value(name),
    }
    .map_err(|_| ERROR.into())
}

// 卸载项是专用键。只在键下没有其他内容时删除。
fn remove_empty(parent: &RegKey, path: &str, key: &RegKey) -> Result<()> {
    let info = key.query_info().map_err(|_| ERROR)?;
    if info.values == 0 && info.sub_keys == 0 {
        parent.delete_subkey(path).map_err(|_| ERROR)?;
    }
    Ok(())
}

pub(crate) struct Undo {
    parent: RegKey,
    path: &'static str,
    name: &'static str,
    previous: Option<Raw>,
    written: Option<Raw>,
}

impl Undo {
    /// 核对提交后的值再还原，外部并发修改优先保留。
    pub(crate) fn restore(self) -> Result<()> {
        let (key, _) = create(&self.parent, self.path)?;
        if read(&key, self.name)? != self.written {
            return Err(ERROR.into());
        }
        write(&key, self.name, self.previous.as_ref())?;
        if self.path == APPS {
            remove_empty(&self.parent, APPS, &key)?;
        }
        Ok(())
    }
}

fn change(
    parent: &RegKey,
    path: &'static str,
    key: &RegKey,
    name: &'static str,
    previous: Option<Raw>,
    written: Option<Raw>,
    changes: &mut Changes,
) -> Result<()> {
    if previous == written {
        return Ok(());
    }
    let copy = parent
        .open_subkey_with_flags("", KEY_READ | KEY_WRITE)
        .map_err(|_| ERROR)?;
    if read(key, name)? != previous {
        return Err("注册表内容已变化，请稍后重试。".into());
    }
    write(key, name, written.as_ref())?;
    changes.registry(Undo {
        parent: copy,
        path,
        name,
        previous,
        written,
    });
    Ok(())
}

// 只向用户 PATH 追加专用 bin 目录，不展开其他程序的环境变量，也不接管已有项。
fn command_path(parent: &RegKey, root: &Path, enable: bool, changes: &mut Changes) -> Result<()> {
    let marker = root.join(PATH_MARK);
    if !enable && !marker.is_file() {
        return Ok(());
    }
    let bin = root.join("bin");
    let target = bin
        .to_str()
        .filter(|s| !s.contains([';', '%']))
        .ok_or("安装路径不适合注册命令入口。")?;
    let (env, _) = create(parent, ENV)?;
    let old = read(&env, "Path")?;
    let mut kind = REG_EXPAND_SZ;
    let mut value = String::new();
    if let Some(data) = &old {
        if !matches!(data.vtype, REG_EXPAND_SZ | REG_SZ) {
            return Err(ERROR.into());
        }
        kind = data.vtype.clone();
        value = String::from_reg_value(data).map_err(|_| ERROR)?;
    }
    if enable {
        if value.split(';').any(|s| {
            s.trim_matches('"')
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(target)
        }) {
            return Ok(());
        }
        if !value.is_empty() {
            value.push(';');
        }
        value.push_str(target);
        if value.encode_utf16().count() >= 32767 {
            return Err("用户 PATH 已达到长度上限。".into());
        }
        changes.write(&marker, if old.is_none() { b"new" } else { b"add" })?;
    } else {
        let mut entries: Vec<_> = value.split(';').collect();
        if let Some(pos) = entries.iter().rposition(|s| *s == target) {
            entries.remove(pos);
        }
        value = entries.join(";");
    }
    let next = if !enable && value.is_empty() && std::fs::read(&marker).is_ok_and(|s| s == b"new") {
        None
    } else {
        let mut data = raw(value);
        data.vtype = kind;
        Some(data)
    };
    change(parent, ENV, &env, "Path", old, next, changes)?;
    if !enable {
        changes.remove(&marker)?;
    }
    Ok(())
}

fn application(
    parent: &RegKey,
    root: &Path,
    version: Option<&str>,
    changes: &mut Changes,
) -> Result<()> {
    let manager = root.join(MANAGER);
    let path = manager.to_str().ok_or(ERROR)?;
    let uninstall = raw(format!("\"{path}\" --uninstall"));
    let key = match parent.open_subkey_with_flags(APPS, KEY_READ | KEY_WRITE) {
        Ok(key) => {
            if read(&key, "UninstallString")?.as_ref() != Some(&uninstall) {
                if version.is_none() {
                    return Ok(());
                }
                return Err("Windows 已注册其他同名软件，保留原卸载入口。".into());
            }
            key
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if version.is_none() {
                return Ok(());
            }
            let (key, disposition) = create(parent, APPS)?;
            if disposition != REG_CREATED_NEW_KEY {
                return Err(ERROR.into());
            }
            key
        }
        Err(_) => return Err(ERROR.into()),
    };
    for (name, data) in [
        ("UninstallString", uninstall),
        ("DisplayName", raw("Codex Theme")),
        ("DisplayVersion", raw(version.unwrap_or_default())),
        ("InstallLocation", raw(root.to_str().ok_or(ERROR)?)),
        ("DisplayIcon", raw(format!("\"{path}\",0"))),
        ("NoModify", raw(1u32)),
        ("NoRepair", raw(1u32)),
    ] {
        change(
            parent,
            APPS,
            &key,
            name,
            read(&key, name)?,
            version.map(|_| data),
            changes,
        )?;
    }
    if version.is_none() {
        remove_empty(parent, APPS, &key)?;
    }
    Ok(())
}

/// 新装、转换、修复及回退均由持有安装锁的调用方执行。
pub(crate) fn sync(
    root: &Path,
    had_gui: bool,
    next: Option<Mode>,
    version: Option<&str>,
    changes: &mut Changes,
) -> Result<()> {
    #[cfg(not(test))]
    let user = RegKey::predef(HKEY_CURRENT_USER);
    #[cfg(test)]
    let user = test_host::key(root);
    let full = next == Some(Mode::Full);
    if next.is_some() && !root.join(CLI).is_file() {
        return Err(ERROR.into());
    }
    command_path(&user, root, next.is_some(), changes)?;
    if had_gui || full {
        links::manager_link(root, full, changes)?;
        application(
            &user,
            root,
            if full {
                Some(version.ok_or(ERROR)?)
            } else {
                None
            },
            changes,
        )?;
    }
    Ok(())
}

/// 通知资源管理器刷新后续终端的环境，避免在持有安装锁时等待其他程序。
pub(crate) fn notify_environment() {
    if cfg!(test) {
        return;
    }
    use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
    // SAFETY: 环境名称是静态宽字符串，消息使用有界超时。
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            w!("Environment") as isize,
            SMTO_ABORTIFHUNG,
            100,
            std::ptr::null_mut(),
        );
    }
}

// 仅库测试编译此接口。每个线程显式绑定一次性目录和易失用户键，
// 即使测试误传了生产路径也会在写入 Windows 入口之前失败。
#[cfg(test)]
pub(crate) mod test_host {
    use super::*;
    use std::{cell::RefCell, path::PathBuf};
    thread_local! { static ROOT:RefCell<Option<(PathBuf,String)>>=const{RefCell::new(None)}; }

    pub(super) fn bind(root: &Path, id: &str) {
        assert!(id.starts_with(r"Software\CodexThemeTest-"));
        ROOT.with_borrow_mut(|state| *state = Some((root.to_owned(), id.to_owned())));
    }
    pub fn path(root: &Path) -> Option<String> {
        ROOT.with_borrow(|state| {
            state.as_ref().map(|(expected, id)| {
                assert_eq!(root, expected);
                id.clone()
            })
        })
    }
    pub fn key(root: &Path) -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(path(root).unwrap(), KEY_WRITE | KEY_READ)
            .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Scope(String);
    impl Drop for Scope {
        fn drop(&mut self) {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            assert!(self.0.starts_with(r"Software\CodexThemeTest-"));
            user.delete_subkey_all(&self.0).unwrap();
            assert!(user.open_subkey(&self.0).is_err());
        }
    }

    #[test]
    #[ignore = "在易失用户键和临时菜单连续安装、切换、修复与卸载，不执行模拟服务"]
    fn volatile_login_complete_lifecycle() -> Result<()> {
        use crate::{
            deployment::{self, Mode::*},
            installer::{Action::*, execute},
            links::SERVICE,
            registration,
        };
        use std::{
            fs,
            io::{Cursor, Write},
        };
        let id = format!(r"Software\CodexThemeTest-{}", uuid::Uuid::new_v4());
        let (user, d) = create(&RegKey::predef(HKEY_CURRENT_USER), &id)?;
        assert_eq!(d, REG_CREATED_NEW_KEY);
        let _scope = Scope(id.clone());
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        test_host::bind(root, &id);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in deployment::FILES {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"fixture").unwrap();
        }
        let payload = zip.finish().unwrap().into_inner();
        let marker = root.join(".local/resident/choice");
        let link = root.join("Codex Theme.lnk");
        let service = root.join(SERVICE);
        let install = |mode| execute(root, Install(Some(mode)), Some(&payload));
        assert_eq!(install(Full)?["installMode"], "full");
        assert!(
            link.is_file()
                && user.open_subkey(APPS).is_ok()
                && registration::login_matches(&service)?
        );
        let installed = crate::maintenance::status(root);
        assert_eq!(installed["startMenu"], true);
        assert_eq!(installed["login"], true);
        fs::write(&marker, b"my-fonts").unwrap();
        execute(root, Login(false), None)?;
        execute(root, Link(false), None)?;
        execute(root, Safe(true), None)?;
        fs::remove_file(root.join(deployment::FILES[1])).unwrap();
        execute(root, Repair, None)?;
        assert!(root.join(deployment::FILES[1]).exists());
        assert!(!registration::login_matches(&service)?);
        assert_eq!(install(ServiceOnly)?["installMode"], "service-only");
        assert!(service.is_file() && root.join(CLI).is_file());
        assert!(!link.exists() && !root.join(MANAGER).exists() && user.open_subkey(APPS).is_err());
        assert!(!root.join(".local").join(deployment::REPAIR).exists());
        assert!(install(ServiceOnly).is_err());
        fs::write(&link, b"user").unwrap();
        assert!(install(Full).is_err());
        assert_eq!(Mode::read(root)?, Some(ServiceOnly));
        assert_eq!(fs::read(&link).unwrap(), b"user");
        fs::remove_file(&link).unwrap();
        install(Full)?;
        let after = crate::maintenance::status(root);
        assert_eq!(after["startMenu"], false);
        assert_eq!(after["safeMode"], true);
        assert_eq!(after["login"], false);
        execute(root, Login(true), None)?;
        execute(root, Uninstall, None)?;
        assert!(!registration::login_matches(&service)? && !service.exists() && !link.exists());
        assert!(user.open_subkey(APPS).is_err());
        assert!(
            user.open_subkey(ENV)
                .unwrap()
                .get_raw_value("Path")
                .is_err()
        );
        assert_eq!(fs::read(&marker).unwrap(), b"my-fonts");
        assert!(!crate::installer::installed(root));
        Ok(())
    }

    #[test]
    #[ignore = "仅在临时易失键中验证 Windows 注册表的路径和卸载项"]
    fn volatile_login_desktop_path_and_uninstall() -> Result<()> {
        let id = format!(r"Software\CodexThemeTest-{}", uuid::Uuid::new_v4());
        let (key, disposition) = create(&RegKey::predef(HKEY_CURRENT_USER), &id)?;
        assert_eq!(disposition, REG_CREATED_NEW_KEY);
        let _scope = Scope(id);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("空 格");
        std::fs::create_dir_all(root.join(".local")).unwrap();
        let env = create(&key, ENV)?.0;
        let old = r"%USERPROFILE%\some path;D:\dev;";
        let mut path = raw(old);
        path.vtype = REG_EXPAND_SZ;
        env.set_raw_value("Path", &path).unwrap();
        let mut changes = Changes::default();
        command_path(&key, &root, true, &mut changes)?;
        command_path(&key, &root, true, &mut changes)?;
        let registered = env.get_value::<String, _>("Path").unwrap();
        assert_eq!(registered, format!("{old};{}", root.join("bin").display()));
        assert_eq!(env.get_raw_value("Path").unwrap().vtype, REG_EXPAND_SZ);
        application(&key, &root, Some("0.5.0"), &mut changes)?;
        assert!(application(&key, temp.path(), Some("0.5.0"), &mut changes).is_err());
        let read_version = || {
            key.open_subkey(APPS)
                .unwrap()
                .get_value::<String, _>("DisplayVersion")
                .unwrap()
        };
        assert_eq!(read_version(), "0.5.0");
        let mut undo = Changes::default();
        application(&key, &root, Some("1.0.0"), &mut undo)?;
        application(&key, &root, None, &mut undo)?;
        assert!(key.open_subkey(APPS).is_err());
        undo.rollback()?;
        assert_eq!(read_version(), "0.5.0");
        changes.rollback()?;
        assert!(key.open_subkey(APPS).is_err());
        assert_eq!(env.get_raw_value("Path").unwrap(), path);
        command_path(&key, &root, true, &mut Changes::default())?;
        env.set_value("Path", &format!("{registered};E:\\other"))
            .unwrap();
        command_path(&key, &root, false, &mut Changes::default())?;
        assert_eq!(
            env.get_value::<String, _>("Path").unwrap(),
            format!("{old};E:\\other")
        );
        Ok(())
    }
}
