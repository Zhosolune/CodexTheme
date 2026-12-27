use crate::{Result, changes::Changes, windows};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_api::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_Startup, ILIsEqual, IShellLinkW,
            KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath,
            SHParseDisplayName, SLGP_RAWPATH, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

// 只通知资源管理器刷新已更新的单个图标或链接，不删除系统缓存。
fn notify(path: &Path) {
    let wide = HSTRING::from(path);
    // SAFETY: Shell 在本次调用期间使用以零结尾的本地路径。
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(wide.as_ptr().cast()),
            None,
        )
    }
}

struct Apartment;
impl Apartment {
    /// 在当前线程进入快捷方式所需的 COM 单元。
    fn start() -> Result<Self> {
        // SAFETY: 调用线程进入单线程单元，成功后由 Drop 对称释放。
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map_err(|_| "无法初始化 Windows 快捷方式服务。")?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// 使用系统已知文件夹，兼容重定向至其他驱动器或 OneDrive 的桌面。
pub(crate) fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: 复制系统分配的路径后释放原指针。
    unsafe {
        let value = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)
            .map_err(|_| "无法定位当前用户的系统目录。")?;
        let path = PathBuf::from(OsString::from_wide(value.as_wide()));
        CoTaskMemFree(Some(value.0.cast()));
        Ok(path)
    }
}

const ERROR: &str = "无法读写 ChatGPT 快捷方式，请检查文件权限。";
const CHANGED: &str = "快捷方式已被其他程序修改，已保留现场及备份，请检查后再试。";
pub const SERVICE: &str = "CodexThemeService.exe";

/// 仅从系统已知目录生成候选路径，备份中不接受外部指定的还原位置。
struct Locations {
    desktop: PathBuf,
    menu: PathBuf,
    startup: PathBuf,
}

impl Locations {
    /// 使用 Windows 已知目录，支持桌面重定向。
    fn current() -> Result<Self> {
        Ok(Self {
            desktop: known_folder(&FOLDERID_Desktop)?.join("ChatGPT.lnk"),
            menu: known_folder(&FOLDERID_Programs)?.join("ChatGPT.lnk"),
            startup: known_folder(&FOLDERID_Startup)?.join("Codex 主题服务.lnk"),
        })
    }
    // 保留旧版入口键名，兼容历史原件。
    fn candidates(&self) -> Vec<(&'static str, PathBuf)> {
        use std::os::windows::fs::MetadataExt;
        let mut items = vec![
            ("desktop", self.desktop.clone()),
            ("menu", self.menu.clone()),
            ("desktop-codex", self.desktop.with_file_name("Codex.lnk")),
            ("menu-codex", self.menu.with_file_name("Codex.lnk")),
        ];
        let group = self.menu.with_file_name("OpenAI");
        if fs::symlink_metadata(&group)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        {
            items.push(("openai-chatgpt", group.join("ChatGPT.lnk")));
            items.push(("openai-codex", group.join("Codex.lnk")));
        }
        items
    }

    // 仅用于识别和还原旧版创建的专用入口。
    fn dedicated(&self) -> [(&'static str, PathBuf); 2] {
        [
            (
                "desktop-theme",
                self.desktop.with_file_name("ChatGPT (Codex Theme).lnk"),
            ),
            (
                "menu-theme",
                self.menu.with_file_name("ChatGPT (Codex Theme).lnk"),
            ),
        ]
    }
}

// shell:AppsFolder 链接没有常规路径，必须与官方应用标识对应的项目列表完全一致。
fn is_packaged(link: &IShellLinkW) -> bool {
    // SAFETY: 两个项目列表都由 Shell 分配，比较后在同一线程释放。
    unsafe {
        let Ok(item) = link.GetIDList() else {
            return false;
        };
        if item.is_null() {
            return false;
        }
        let mut expected = ptr::null_mut();
        let same = SHParseDisplayName(&HSTRING::from(APP), None, &mut expected, 0, None).is_ok()
            && !expected.is_null()
            && ILIsEqual(item, expected).as_bool();
        CoTaskMemFree(Some(item.cast()));
        CoTaskMemFree(Some(expected.cast()));
        same
    }
}

const APP: &str = r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App";

struct Link {
    shell: IShellLinkW,
    path: PathBuf,
    args: String,
    packaged: bool,
    icon: PathBuf,
    icon_index: i32,
    hotkey: u16,
    description: String,
    working_dir: PathBuf,
}

// 只读取原始字段，不触发 Shell 解析或启动目标。
fn inspect(path: &Path) -> Result<Link> {
    let read = || -> windows_api::core::Result<Link> {
        let mut buf = vec![0u16; 32768];
        let text =
            |s: &[u16]| String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default());
        // SAFETY: 接口只在当前 COM 单元内使用，缓冲区由本函数持有。
        unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = shell.cast()?;
            file.Load(&HSTRING::from(path), STGM_READ)?;
            shell.GetPath(&mut buf, ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
            let target = PathBuf::from(text(&buf));
            let packaged = target.as_os_str().is_empty() && is_packaged(&shell);
            let mut index = 0;
            shell.GetIconLocation(&mut buf, &mut index)?;
            let icon = PathBuf::from(text(&buf));
            let hotkey = shell.GetHotkey()?;
            shell.GetDescription(&mut buf)?;
            let description = text(&buf);
            shell.GetWorkingDirectory(&mut buf)?;
            let working_dir = PathBuf::from(text(&buf));
            shell.GetArguments(&mut buf)?;
            Ok(Link {
                shell,
                path: target,
                args: text(&buf),
                icon,
                packaged,
                icon_index: index,
                hotkey,
                description,
                working_dir,
            })
        }
    };
    read().map_err(|_| ERROR.into())
}

// 已存在的非官方链接、用户参数、文件系统重解析点都保留。
fn plain_file(path: &Path) -> Result<bool> {
    use std::os::windows::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 && m.len() < 1024 * 1024 => {
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(CHANGED.into()),
    }
}

/// 原版联动使用默认配置和本机回环地址。
pub fn arguments(installation: u16) -> String {
    format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port=0 {} --codex-theme-install={installation}",
        windows::MAIN_MARKER
    )
}

// 仅在恢复旧版固定端口入口时识别历史参数。
fn fixed_arguments(port: u16) -> String {
    format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port} {}",
        windows::MAIN_MARKER
    )
}

// 只在残留旧版备份或旧登录方式时进入 Shell。新安装和日常运行均不枚举入口。
pub(crate) fn migrate(
    dir: &Path,
    service: &Path,
    installation: u16,
    changes: &mut Changes,
) -> Result<bool> {
    let _com = Apartment::start()?;
    restore(dir, &Locations::current()?, service, installation, changes)
}

// 已过期的商店安装路径不能直接还原。保留原快捷方式属性，把目标修回官方 AppsFolder 项。
fn native_target(dir: &Path, original: &Link) -> Result<Vec<u8>> {
    let temp = dir.join(format!("{}.lnk", uuid::Uuid::new_v4()));
    let save = || -> windows_api::core::Result<()> {
        let mut item = ptr::null_mut();
        // SAFETY: 项目标识由 Shell 分配，SetIDList 复制后立即释放。只保存临时副本。
        unsafe {
            SHParseDisplayName(&HSTRING::from(APP), None, &mut item, 0, None)?;
            let result = original.shell.SetIDList(item);
            CoTaskMemFree(Some(item.cast()));
            result?;
            original.shell.SetWorkingDirectory(&HSTRING::new())?;
            if original.icon == original.path {
                original.shell.SetIconLocation(&HSTRING::new(), 0)?;
            }
            let file: IPersistFile = original.shell.cast()?;
            file.Save(&HSTRING::from(temp.as_path()), false)
        }
    };
    let result = save().map_err(|_| ERROR.to_owned()).and_then(|_| {
        let saved = inspect(&temp)?;
        if !saved.packaged || !saved.args.is_empty() {
            return Err(ERROR.into());
        }
        fs::read(&temp).map_err(|_| ERROR.into())
    });
    if temp.exists() {
        fs::remove_file(temp).map_err(|_| ERROR)?;
    }
    result
}

// 旧版没有为普通入口保存写入后的指纹。只接受本安装的参数、图标和未变化的用户属性。
fn unchanged(dir: &Path, current: &Link, original: &Link) -> bool {
    let known_icon = current.icon.as_os_str().is_empty()
        || current.icon == current.path
        || windows::official_path(&current.icon)
        || ["chatgpt.ico", "chatgpt-light.ico", "chatgpt-dark.ico"]
            .iter()
            .any(|name| current.icon == dir.join(name))
        || dir
            .parent()
            .is_some_and(|p| current.icon == p.join("codex.ico"));
    let attributes_match = if original.packaged {
        current.description.is_empty() && current.hotkey == 0
    } else {
        current.description == original.description && current.hotkey == original.hotkey
    };
    known_icon
        && attributes_match
        && current.icon_index == 0
        && (current.working_dir.as_os_str().is_empty()
            || current.path.parent() == Some(&current.working_dir))
}

// 读入校验前快照。还原前 Changes 会再次比对，拒绝覆盖迁移过程中发生的改动。
fn snapshot(path: &Path) -> Result<Option<Vec<u8>>> {
    if plain_file(path)? {
        if fs::symlink_metadata(path)
            .map_err(|_| ERROR)?
            .permissions()
            .readonly()
        {
            return Err(CHANGED.into());
        }
        Ok(Some(fs::read(path).map_err(|_| ERROR)?))
    } else {
        Ok(None)
    }
}

// 返回是否仍有无法安全处理的备份。已删除的快捷方式不重建，其他安装和用户改动均保留。
fn restore(
    dir: &Path,
    locations: &Locations,
    service: &Path,
    installation: u16,
    changes: &mut Changes,
) -> Result<bool> {
    let alias = windows::alias_path()?;
    let official = |path: &Path| path == alias || windows::official_path(path);
    let args = arguments(installation);
    let fixed = fixed_arguments(installation);
    let owned = |item: &Link| (item.args == args || item.args == fixed) && official(&item.path);
    let mut pending = false;
    // 用户锁定或替换的入口不影响其他入口的迁移。真正写入失败则由安装事务回滚。
    match snapshot(&locations.startup) {
        Ok(Some(before))
            if inspect(&locations.startup)
                .is_ok_and(|item| item.path == service && item.args.is_empty()) =>
        {
            changes.checked(&locations.startup, before, None)?;
            notify(&locations.startup);
        }
        Err(_) => pending = true,
        _ => {}
    }
    for (key, path) in locations.dedicated() {
        let record = dir.join(format!("{key}.created"));
        let Ok(saved) = snapshot(&record) else {
            pending = true;
            continue;
        };
        let Some(saved) = saved else {
            continue;
        };
        let Ok(before) = snapshot(&path) else {
            pending = true;
            continue;
        };
        if let Some(before) = before {
            if before != saved || !inspect(&path).is_ok_and(|item| owned(&item)) {
                pending = true;
                continue;
            }
            changes.checked(&path, before, None)?;
            notify(&path);
        }
        changes.checked(&record, saved, None)?;
    }
    for (key, path) in locations.candidates() {
        let backup = dir.join(format!("{key}.original"));
        let Ok(bytes) = snapshot(&backup) else {
            pending = true;
            continue;
        };
        let Some(bytes) = bytes else {
            continue;
        };
        let Ok(before) = snapshot(&path) else {
            pending = true;
            continue;
        };
        if let Some(before) = before
            && before != bytes
        {
            let (Ok(current), Ok(original)) = (inspect(&path), inspect(&backup)) else {
                pending = true;
                continue;
            };
            if !owned(&current)
                || !original.args.is_empty()
                || !(original.packaged || official(&original.path))
                || !unchanged(dir, &current, &original)
            {
                pending = true;
                continue;
            }
            let repaired;
            let content = if original.packaged || original.path == alias || original.path.is_file()
            {
                &bytes
            } else {
                let Ok(native) = native_target(dir, &original) else {
                    pending = true;
                    continue;
                };
                repaired = native;
                &repaired
            };
            changes.checked(&path, before, Some(content))?;
            notify(&path);
        }
        changes.checked(&backup, bytes, None)?;
    }
    Ok(pending)
}

/// 仅由 doctor 调用，提示带有旧联动参数的固定项，不修改任务栏。
pub fn pinned_warning() -> bool {
    use windows_api::Win32::UI::Shell::FOLDERID_RoamingAppData;
    let Ok(_com) = Apartment::start() else {
        return false;
    };
    let Ok(base) = known_folder(&FOLDERID_RoamingAppData) else {
        return false;
    };
    let pinned = base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    ["ChatGPT.lnk", "Codex.lnk", "ChatGPT (Codex Theme).lnk"]
        .iter()
        .any(|name| {
            let path = pinned.join(name);
            plain_file(&path).unwrap_or(false)
                && inspect(&path).is_ok_and(|item| {
                    item.args
                        .split_ascii_whitespace()
                        .any(|arg| arg == windows::MAIN_MARKER)
                })
        })
}

/// 仅管理独立的 Codex Theme 入口，不替换用户已有的同名快捷方式。
pub(crate) fn manager_link(root: &Path, enable: bool, changes: &mut Changes) -> Result<()> {
    let _com = Apartment::start()?;
    #[cfg(not(test))]
    let path = known_folder(&FOLDERID_Programs)?.join("Codex Theme.lnk");
    #[cfg(test)]
    let path = root.join("Codex Theme.lnk");
    manage_menu(root, &path, enable, changes)
}

fn manage_menu(root: &Path, path: &Path, enable: bool, changes: &mut Changes) -> Result<()> {
    let exe = root.join(crate::deployment::MANAGER);
    if plain_file(path)? {
        let bytes = crate::changes::read(path)?.ok_or(CHANGED)?;
        let own = inspect(path)
            .is_ok_and(|lnk| same_target(&lnk.path, &exe) && lnk.args.is_empty() && !lnk.packaged);
        if !own && enable {
            return Err("开始菜单已存在其他 Codex Theme 入口，已保留原件。".into());
        }
        if own && !enable {
            changes.checked(path, bytes, None)?;
        }
    } else if enable {
        changes.create(path, &render(&root.join(".local"), &exe, "", None)?)?;
    }
    notify(path);
    Ok(())
}

// Windows Shell 会按磁盘上的真实大小写返回已存在的目标。
fn same_target(a: &Path, b: &Path) -> bool {
    a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

// 在安装目录生成可回滚的快捷方式内容，生成后核对目标及参数。
fn render(dir: &Path, exe: &Path, args: &str, icon: Option<&Path>) -> Result<Vec<u8>> {
    let temp = dir.join(format!("{}.lnk", uuid::Uuid::new_v4()));
    let save = || -> windows_api::core::Result<()> {
        // SAFETY: 在已初始化的 COM 单元生成临时快捷方式。
        unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.SetPath(&HSTRING::from(exe))?;
            shell.SetArguments(&HSTRING::from(args))?;
            if let Some(icon) = icon {
                shell.SetIconLocation(&HSTRING::from(icon), 0)?;
            }
            if let Some(parent) = exe.parent() {
                shell.SetWorkingDirectory(&HSTRING::from(parent))?;
            }
            let file: IPersistFile = shell.cast()?;
            file.Save(&HSTRING::from(temp.as_path()), false)
        }
    };
    let result = save()
        .map_err(|e| format!("保存入口失败（{}）。", e.code().0))
        .and_then(|_| {
            let saved = inspect(&temp)?;
            if !same_target(&saved.path, exe) || saved.args != args {
                return Err("快捷方式目标不一致。".into());
            }
            fs::read(&temp).map_err(|_| ERROR.into())
        });
    let _ = fs::remove_file(&temp);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_start_menu_and_rollback() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join(".local")).unwrap();
        fs::write(root.join(crate::deployment::MANAGER), b"fixture").unwrap();
        let path = root.join("Codex Theme.lnk");
        let mut changes = Changes::default();
        manage_menu(root, &path, true, &mut changes).expect("创建菜单");
        assert!(same_target(
            &inspect(&path).expect("复查菜单").path,
            &root.join(crate::deployment::MANAGER)
        ));
        manage_menu(root, &path, true, &mut changes).expect("复用菜单");
        changes.rollback()?;
        assert!(!path.exists());
        fs::write(&path, b"user shortcut").unwrap();
        assert!(manage_menu(root, &path, true, &mut Changes::default()).is_err());
        manage_menu(root, &path, false, &mut Changes::default())?;
        assert_eq!(fs::read(&path).unwrap(), b"user shortcut");
        Ok(())
    }
    fn locations(dir: &Path) -> (Locations, PathBuf) {
        let desktop = dir.join("Desktop");
        let menu = dir.join("Programs");
        fs::create_dir(&desktop).unwrap();
        fs::create_dir_all(menu.join("OpenAI")).unwrap();
        (
            Locations {
                desktop: desktop.join("ChatGPT.lnk"),
                menu: menu.join("ChatGPT.lnk"),
                startup: dir.join("login.lnk"),
            },
            PathBuf::from(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_0.0.0.9_x64__2p2nqsd0c76g0\app\Codex.exe",
            ),
        )
    }
    // 在临时目录中覆盖历史六个位置、两代端口、登录项、旧专用入口和回滚。
    fn migrate_managed_links(dir: &Path, exe: &Path) -> Result<()> {
        let (places, _) = locations(dir);
        let alias = windows::alias_path()?;
        let service = dir.join(SERVICE);
        let original = render(dir, exe, "", None)?;
        let args = arguments(45123);
        let cached = dir.join("chatgpt-light.ico");
        let legacy = render(dir, exe, &fixed_arguments(45123), Some(exe))?;
        let dynamic = render(dir, &alias, &args, Some(&cached))?;
        for (i, (key, path)) in places.candidates().into_iter().enumerate() {
            fs::write(&path, if i % 2 == 0 { &legacy } else { &dynamic }).unwrap();
            fs::write(dir.join(format!("{key}.original")), &original).unwrap();
        }
        for (key, path) in places.dedicated() {
            fs::write(&path, &dynamic).unwrap();
            fs::write(dir.join(format!("{key}.created")), &dynamic).unwrap();
        }
        let startup = render(dir, &service, "", None)?;
        fs::write(&places.startup, &startup).unwrap();
        let mut changes = Changes::default();
        assert!(!restore(dir, &places, &service, 45123, &mut changes)?);
        assert!(!places.startup.exists());
        for (key, path) in places.dedicated() {
            assert!(!path.exists() && !dir.join(format!("{key}.created")).exists());
        }
        for (key, path) in places.candidates() {
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(!dir.join(format!("{key}.original")).exists());
        }
        assert!(!cached.exists());
        changes.rollback()?;
        assert_eq!(fs::read(&places.startup).unwrap(), startup);
        assert_eq!(fs::read(&places.desktop).unwrap(), legacy);
        assert_eq!(fs::read(&places.menu).unwrap(), dynamic);
        assert!(places.dedicated().iter().all(|(_, p)| p.exists()));
        for _ in 0..2 {
            assert!(!restore(
                dir,
                &places,
                &service,
                45123,
                &mut Changes::default()
            )?);
        }
        assert!(
            places
                .candidates()
                .iter()
                .all(|(_, p)| fs::read(p).unwrap() == original)
        );
        Ok(())
    }

    #[test]
    fn legacy_restore_and_rollback() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        migrate_managed_links(temp.path(), &windows::alias_path()?)
    }

    #[test]
    fn changes_deletions_and_unrelated_links_are_preserved() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, _) = locations(dir);
        let alias = windows::alias_path()?;
        let original = render(dir, &alias, "", None)?;
        let managed = render(dir, &alias, &arguments(1), None)?;
        let custom = render(dir, &alias, &arguments(1), Some(&dir.join("mine.ico")))?;
        let changed = render(dir, &alias, "--custom", None)?;
        for (i, (key, path)) in places.candidates().into_iter().enumerate() {
            if i != 4 {
                fs::write(dir.join(format!("{key}.original")), &original).unwrap();
            }
            if i != 3 {
                fs::write(
                    &path,
                    match i {
                        0 => &custom,
                        1 => &changed,
                        2 => &managed,
                        4 => &managed,
                        _ => &original,
                    },
                )
                .unwrap();
            }
        }
        let (key, special) = places.dedicated()[0].clone();
        fs::write(dir.join(format!("{key}.created")), &managed).unwrap();
        fs::write(&special, &custom).unwrap();
        fs::write(&places.startup, &changed).unwrap();
        assert!(restore(
            dir,
            &places,
            &dir.join(SERVICE),
            1,
            &mut Changes::default()
        )?);
        assert_eq!(fs::read(&places.startup).unwrap(), changed);
        assert_eq!(fs::read(special).unwrap(), custom);
        for (i, (key, path)) in places.candidates().into_iter().enumerate() {
            assert_eq!(dir.join(format!("{key}.original")).exists(), i < 2);
            if i == 3 {
                assert!(!path.exists());
            } else {
                assert_eq!(
                    &fs::read(path).unwrap(),
                    match i {
                        0 => &custom,
                        1 => &changed,
                        4 => &managed,
                        _ => &original,
                    }
                );
            }
        }
        Ok(())
    }

    #[test]
    fn readonly_link_keeps_its_backup_without_blocking_other_restores() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, _) = locations(dir);
        let alias = windows::alias_path()?;
        let managed = render(dir, &alias, &arguments(1), None)?;
        let original = render(dir, &alias, "", None)?;
        for (key, path) in places.candidates() {
            fs::write(&path, &managed).unwrap();
            fs::write(dir.join(format!("{key}.original")), &original).unwrap();
        }
        let perms = fs::metadata(&places.desktop).unwrap().permissions();
        let mut locked = perms.clone();
        locked.set_readonly(true);
        fs::set_permissions(&places.desktop, locked).unwrap();
        let result = restore(dir, &places, &dir.join(SERVICE), 1, &mut Changes::default());
        fs::set_permissions(&places.desktop, perms).unwrap();
        assert!(result?);
        assert_eq!(fs::read(&places.desktop).unwrap(), managed);
        assert_eq!(fs::read(&places.menu).unwrap(), original);
        assert!(dir.join("desktop.original").is_file());
        assert!(!restore(
            dir,
            &places,
            &dir.join(SERVICE),
            1,
            &mut Changes::default()
        )?);
        assert_eq!(fs::read(&places.desktop).unwrap(), original);
        Ok(())
    }

    #[test]
    fn wrong_installation_and_invalid_backup_are_never_applied() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, _) = locations(dir);
        let alias = windows::alias_path()?;
        let service = dir.join(SERVICE);
        let managed = render(dir, &alias, &arguments(1), None)?;
        for (key, path) in places.candidates() {
            fs::write(&path, &managed).unwrap();
            fs::write(
                dir.join(format!("{key}.original")),
                render(dir, &alias, "", None)?,
            )
            .unwrap();
        }
        assert!(restore(dir, &places, &service, 2, &mut Changes::default())?);
        fs::write(
            dir.join("desktop.original"),
            render(dir, &service, "", None)?,
        )
        .unwrap();
        fs::write(dir.join("menu.original"), b"invalid").unwrap();
        assert!(restore(dir, &places, &service, 1, &mut Changes::default())?);
        assert_eq!(fs::read(&places.desktop).unwrap(), managed);
        assert_eq!(fs::read(&places.menu).unwrap(), managed);
        assert!(dir.join("menu.original").exists());
        Ok(())
    }

    #[test]
    #[ignore = "仅在临时目录中使用当前商店程序和 AppsFolder 官方标识验证历史迁移"]
    fn real_alias_shortcuts() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let exe = windows::locate()?.exe;
        windows::checked_alias(&exe)?;
        migrate_managed_links(temp.path(), &exe)?;
        let stale = tempfile::tempdir().unwrap();
        let dir = stale.path();
        let (places, old) = locations(dir);
        fs::write(
            dir.join("desktop.original"),
            render(dir, &old, "", Some(&old))?,
        )
        .unwrap();
        fs::write(
            &places.desktop,
            render(dir, &windows::alias_path()?, &arguments(1), None)?,
        )
        .unwrap();
        assert!(!restore(
            dir,
            &places,
            &dir.join(SERVICE),
            1,
            &mut Changes::default()
        )?);
        let restored = inspect(&places.desktop)?;
        assert!(restored.packaged && restored.args.is_empty());
        let bytes = fs::read(&places.desktop).unwrap();
        fs::write(dir.join("desktop.original"), &bytes).unwrap();
        fs::write(
            &places.desktop,
            render(dir, &windows::alias_path()?, &arguments(1), None)?,
        )
        .unwrap();
        assert!(!restore(
            dir,
            &places,
            &dir.join(SERVICE),
            1,
            &mut Changes::default()
        )?);
        assert_eq!(fs::read(&places.desktop).unwrap(), bytes);
        Ok(())
    }
}
