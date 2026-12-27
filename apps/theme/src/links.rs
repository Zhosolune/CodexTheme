use crate::{Result, changes::Changes, storage, windows};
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

// 任务栏遵循系统配色，可能与应用和工作室的明暗模式不同。
fn light_taskbar() -> bool {
    use windows_sys::{
        Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        core::w,
    };
    let mut value = 1u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: 查询当前用户的 DWORD，注册表仅读，输出位置与尺寸均为 u32。
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut bytes,
        )
    };
    result != 0 || value != 0
}

// 只通知资源管理器刷新已更新的单个图标或链接，不删除系统缓存。
pub(crate) fn notify(path: &Path) {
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

/// 选择适合任务栏的官方透明图标。
pub fn original_icon(exe: &Path) -> Result<Vec<u8>> {
    icon_for(exe, light_taskbar())
}

// 浅色任务栏使用 lightunplated 中的黑色图形，深色任务栏使用 unplated 中的白色图形。
fn icon_for(exe: &Path, light: bool) -> Result<Vec<u8>> {
    let variant = if light { "lightunplated" } else { "unplated" };
    let assets = exe
        .parent()
        .and_then(Path::parent)
        .ok_or("未找到 Codex 应用资源。")?
        .join("assets");
    let mut images = Vec::new();
    for size in [
        16u32, 20, 24, 30, 32, 36, 40, 44, 48, 60, 64, 72, 80, 96, 128, 256,
    ] {
        let filename = format!("Square44x44Logo.targetsize-{size}_altform-{variant}.png");
        let Ok(bytes) = fs::read(assets.join(filename)) else {
            continue;
        };
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            && bytes.len() >= 24
            && bytes[16..20] == size.to_be_bytes()
            && bytes[20..24] == size.to_be_bytes()
        {
            images.push((size, bytes));
        }
    }
    if images.is_empty() {
        return Err("当前版本没有可用的 Codex 图标。".into());
    }
    let mut icon = vec![0, 0, 1, 0, images.len() as u8, 0];
    let mut offset = (6 + 16 * images.len()) as u32;
    for (size, png) in &images {
        // ICO 的 256 像素尺寸按规范记为 0。
        icon.extend_from_slice(&[*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
        icon.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        icon.extend(png);
    }
    Ok(icon)
}

// 在同一线程上初始化和释放 Shell 的 COM 单元。
pub struct Apartment;
impl Apartment {
    /// 在当前线程进入快捷方式所需的 COM 单元。
    pub fn start() -> Result<Self> {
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
pub struct Locations {
    pub desktop: PathBuf,
    pub menu: PathBuf,
    pub startup: PathBuf,
}

impl Locations {
    /// 使用 Windows 已知目录，支持桌面重定向。
    pub fn current() -> Result<Self> {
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

    #[cfg(test)]
    fn entries(&self) -> [(&'static str, &Path); 2] {
        [("desktop", &self.desktop), ("menu", &self.menu)]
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
        let same = SHParseDisplayName(
            &HSTRING::from(r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App"),
            None,
            &mut expected,
            0,
            None,
        )
        .is_ok()
            && !expected.is_null()
            && ILIsEqual(item, expected).as_bool();
        CoTaskMemFree(Some(item.cast()));
        CoTaskMemFree(Some(expected.cast()));
        same
    }
}

struct Link {
    shell: IShellLinkW,
    path: PathBuf,
    args: String,
    packaged: bool,
    icon: PathBuf,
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
            shell.GetArguments(&mut buf)?;
            Ok(Link {
                shell,
                path: target,
                args: text(&buf),
                icon,
                packaged,
            })
        }
    };
    read().map_err(|_| ERROR.into())
}

// 在临时文件中生成并回读校验，成功后才替换正式入口。
fn render(
    dir: &Path,
    original: Option<&Link>,
    exe: &Path,
    args: &str,
    icon: Option<&Path>,
) -> Result<Vec<u8>> {
    let temp = dir.join(format!("{}.lnk", uuid::Uuid::new_v4()));
    let save = || -> windows_api::core::Result<()> {
        // SAFETY: 普通链接沿用现有属性，商店项目使用包族专属执行别名传递参数。
        unsafe {
            let shell: IShellLinkW = match original.filter(|v| !v.packaged) {
                Some(old) => old.shell.clone(),
                None => CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?,
            };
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
    let result = save().map_err(|_| ERROR.to_owned()).and_then(|_| {
        let saved = inspect(&temp)?;
        if saved.path != exe || saved.args != args {
            return Err(ERROR.into());
        }
        fs::read(&temp).map_err(|_| ERROR.into())
    });
    let _ = fs::remove_file(&temp);
    result
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    storage::atomic_write(path, bytes).map_err(|_| ERROR.into())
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

/// 快捷方式与原版联动共享参数，始终使用默认配置和本机回环地址。
pub fn arguments(installation: u16) -> String {
    format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port=0 {} --codex-theme-install={installation}",
        windows::MAIN_MARKER
    )
}

// 只用于识别旧版受管入口和向旧版回退。
fn fixed_arguments(port: u16) -> String {
    format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port} {}",
        windows::MAIN_MARKER
    )
}

/// 汇总可用入口、自启状态及是否残留旧版直连入口，不返回用户路径。
pub fn check(
    dir: &Path,
    places: &Locations,
    service: &Path,
    installation: u16,
) -> (usize, bool, bool) {
    let args = arguments(installation);
    let alias = windows::alias_path().ok();
    let mut legacy = false;
    let mut matches = |p: &Path| {
        if !plain_file(p).unwrap_or(false) {
            return false;
        }
        let Ok(item) = inspect(p) else {
            return false;
        };
        if item.args == fixed_arguments(installation)
            && (windows::official_path(&item.path) || Some(&item.path) == alias.as_ref())
        {
            legacy = true;
        }
        if item.args != args {
            return false;
        }
        legacy |= windows::official_path(&item.path);
        Some(&item.path) == alias.as_ref()
    };
    let mut count = 0;
    for (key, path) in places.candidates() {
        let backup = dir.join(format!("{key}.original"));
        if matches(&path)
            && plain_file(&backup).unwrap_or(false)
            && inspect(&backup).is_ok_and(|old| {
                old.args.is_empty()
                    && (old.packaged
                        || windows::official_path(&old.path)
                        || Some(&old.path) == alias.as_ref())
            })
        {
            count += 1;
        }
    }
    for (key, path) in places.dedicated() {
        let backup = dir.join(format!("{key}.created"));
        if matches(&path)
            && plain_file(&backup).unwrap_or(false)
            && fs::read(&backup).is_ok_and(|b| fs::read(&path).is_ok_and(|p| p == b))
        {
            count += 1;
        }
    }
    let login = plain_file(&places.startup).unwrap_or(false)
        && inspect(&places.startup).is_ok_and(|item| item.path == service && item.args.is_empty());
    (count, login, legacy)
}

/// 仅提示任务栏中仍使用旧参数的官方入口，保留系统固定项原样。
pub fn pinned_warning(installation: u16) -> bool {
    use windows_api::Win32::UI::Shell::FOLDERID_RoamingAppData;
    let Ok(base) = known_folder(&FOLDERID_RoamingAppData) else {
        return false;
    };
    let pinned = base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let alias = windows::alias_path().ok();
    ["ChatGPT.lnk", "Codex.lnk", "ChatGPT (Codex Theme).lnk"]
        .iter()
        .any(|name| {
            let path = pinned.join(name);
            plain_file(&path).unwrap_or(false)
                && inspect(&path).is_ok_and(|item| {
                    item.packaged
                        || windows::official_path(&item.path)
                        || Some(&item.path) == alias.as_ref()
                            && item.args != arguments(installation)
                })
        })
}

/// 安装和巡检使用动态端口，回退时根据目标服务版本生成它能识别的参数。
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Install,
    Maintain,
    Fixed,
}

/// 后台巡检只维护已接管的现有入口，不恢复用户手动删除的快捷方式。
pub fn maintain(dir: &Path, locations: &Locations, exe: &Path, installation: u16) -> Result<()> {
    let mut changes = Changes::default();
    if let Err(error) = configure(
        dir,
        locations,
        exe,
        installation,
        Mode::Maintain,
        &mut changes,
    ) {
        changes.rollback()?;
        return Err(error);
    }
    Ok(())
}

/// 只维护现有快捷方式。商店入口由系统管理，安装和修复都不再添加图标。
pub(crate) fn configure(
    dir: &Path,
    locations: &Locations,
    exe: &Path,
    installation: u16,
    mode: Mode,
    changes: &mut Changes,
) -> Result<usize> {
    let dynamic = arguments(installation);
    let fixed = fixed_arguments(installation);
    let (args, previous) = if mode == Mode::Fixed {
        (fixed, dynamic)
    } else {
        (dynamic, fixed)
    };
    let alias = windows::alias_path()?;
    // 使用不同文件名使已缓存旧白图标的链接也能立即刷新。
    let light = light_taskbar();
    let cached = dir.join(if light {
        "chatgpt-light.ico"
    } else {
        "chatgpt-dark.ico"
    });
    let icon = if let Ok(bytes) = icon_for(exe, light) {
        if fs::read(&cached).as_deref().ok() != Some(bytes.as_slice()) {
            changes.write(&cached, &bytes)?;
            notify(&cached);
        }
        // 同目录旧版托盘入口仍使用固定图标路径。
        if let Some(parent) = dir.parent() {
            let legacy = parent.join("codex.ico");
            if plain_file(&legacy).unwrap_or(false)
                && fs::read(&legacy).as_deref().ok() != Some(bytes.as_slice())
                && let Ok(other) = icon_for(exe, !light)
                && fs::read(&legacy).ok() == Some(other)
            {
                changes.write(&legacy, &bytes)?;
                notify(&legacy);
            }
        }
        cached.as_path()
    } else {
        exe
    };
    let mut count = 0;
    for (key, path) in locations.candidates() {
        let backup = dir.join(format!("{key}.original"));
        let known = plain_file(&backup)?;
        if mode == Mode::Maintain && !known || !plain_file(&path).unwrap_or(false) {
            continue;
        }
        let Ok(before) = fs::read(&path) else {
            continue;
        };
        let Ok(link) = inspect(&path) else { continue };
        if !(link.packaged || windows::official_path(&link.path) || link.path == alias) {
            continue;
        }
        if known && link.path == alias && link.args == args && link.icon == icon {
            count += 1;
            continue;
        }
        if !(link.args.is_empty() || known && (link.args == args || link.args == previous)) {
            continue;
        }
        // 只读入口沿用用户设置。
        if !fs::symlink_metadata(&path).is_ok_and(|m| !m.permissions().readonly()) {
            continue;
        }
        let after = render(dir, Some(&link), &alias, &args, Some(icon))?;
        if !known {
            changes.checked(&backup, None, &before)?;
        }
        changes.checked(&path, Some(before), &after)?;
        notify(&path);
        count += 1;
    }
    for (key, path) in locations.dedicated() {
        let record = dir.join(format!("{key}.created"));
        if !plain_file(&record)? || !plain_file(&path).unwrap_or(false) {
            continue;
        }
        let saved = fs::read(&record).map_err(|_| ERROR)?;
        if fs::read(&path).ok().as_ref() != Some(&saved) {
            continue;
        }
        let item = inspect(&path)?;
        if (item.args != args && item.args != previous)
            || !(windows::official_path(&item.path) || item.path == alias)
        {
            continue;
        }
        if item.path != alias || item.args != args || item.icon != icon {
            let bytes = render(dir, None, &alias, &args, Some(icon))?;
            changes.checked(&path, Some(saved), &bytes)?;
            changes.write(&record, &bytes)?;
            notify(&path);
        }
        count += 1;
    }
    Ok(count)
}

/// 添加可见的当前用户登录启动项，遇到不属于本安装目录的同名文件时停止。
pub(crate) fn startup(
    dir: &Path,
    locations: &Locations,
    service: &Path,
    enable: bool,
    changes: &mut Changes,
) -> Result<()> {
    let link = &locations.startup;
    if plain_file(link)? {
        let item = inspect(link)?;
        if item.path != service || !item.args.is_empty() {
            return Err("已有其他同名启动项，未覆盖。".into());
        }
        if !enable {
            fs::remove_file(link).map_err(|_| ERROR)?;
        }
    } else if enable {
        let bytes = render(dir, None, service, "", None)?;
        changes.checked(link, None, &bytes)?;
    }
    Ok(())
}

/// 恢复时只撤销本服务自己的参数，不覆盖用户后来改过的其他入口。
pub fn restore(dir: &Path, locations: &Locations, installation: u16) -> Result<()> {
    let args = arguments(installation);
    let fixed = fixed_arguments(installation);
    let alias = windows::alias_path()?;
    let official = |path: &Path| path == alias || windows::official_path(path);
    for (key, path) in locations.dedicated() {
        let record = dir.join(format!("{key}.created"));
        if !plain_file(&record)? {
            continue;
        }
        if plain_file(&path)? {
            let expected = fs::read(&record).map_err(|_| ERROR)?;
            if fs::read(&path).ok().as_ref() == Some(&expected) {
                let item = inspect(&path)?;
                if (item.args != args && item.args != fixed) || !official(&item.path) {
                    return Err(CHANGED.into());
                }
                fs::remove_file(&path).map_err(|_| ERROR)?;
                notify(&path);
            } else if inspect(&path).is_ok_and(|item| item.args.contains(windows::MAIN_MARKER)) {
                return Err(CHANGED.into());
            }
        }
        fs::remove_file(record).map_err(|_| ERROR)?;
    }
    for (key, path) in locations.candidates() {
        let path = path.as_path();
        let backup = dir.join(format!("{key}.original"));
        if !plain_file(&backup)? {
            continue;
        }
        if plain_file(path)? {
            let current = inspect(path)?;
            if (current.args == args || current.args == fixed) && official(&current.path) {
                let original = inspect(&backup)?;
                if !original.args.is_empty() || !(original.packaged || official(&original.path)) {
                    return Err(CHANGED.into());
                }
                if original.packaged || original.path == current.path || current.path == alias {
                    write(path, &fs::read(&backup).map_err(|_| ERROR)?)?;
                } else {
                    // 商店更新后旧版本路径可能已不存在，保留当前版本并撤销联动参数。
                    write(
                        path,
                        &render(dir, Some(&original), &current.path, "", Some(&current.path))?,
                    )?;
                }
            } else if !current.args.is_empty() && current.args.contains(windows::MAIN_MARKER) {
                return Err(CHANGED.into());
            }
        }
        notify(path);
        fs::remove_file(&backup).map_err(|_| ERROR)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::locate;

    #[test]
    #[ignore = "在临时目录中核对本机官方入口的副本，不启动程序"]
    fn copy_links_roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir().unwrap();
        eprintln!("测试目录 {}", tmp.path().display());
        let _com = Apartment::start()?;
        let mut real = Locations::current()?;
        // 常驻已启用时复制首次备份，保证还原用例可重复运行。
        let originals = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/resident");
        if originals.join("enabled").exists() {
            real.desktop = originals.join("desktop.original");
            real.menu = originals.join("menu.original");
        }
        let exe = locate()?.exe;
        let locations = Locations {
            desktop: tmp.path().join("桌面.lnk"),
            menu: tmp.path().join("程序.lnk"),
            startup: tmp.path().join("登录.lnk"),
        };
        for ((_, from), (_, to)) in real.entries().into_iter().zip(locations.entries()) {
            fs::copy(from, to).unwrap();
            let info = inspect(to)?;
            eprintln!(
                "入口 包应用={} 当前程序={} 参数为空={}",
                info.packaged,
                info.path == exe,
                info.args.is_empty()
            );
        }
        let dir = tmp.path().join("resident");
        fs::create_dir(&dir).unwrap();
        assert_eq!(
            configure(
                &dir,
                &locations,
                &exe,
                45869,
                Mode::Install,
                &mut Changes::default()
            )?,
            2
        );
        let expected = if light_taskbar() {
            "chatgpt-light.ico"
        } else {
            "chatgpt-dark.ico"
        };
        let desired = dir.join(expected);
        assert_eq!(fs::read(&desired).unwrap(), original_icon(&exe)?);
        assert_ne!(icon_for(&exe, true)?, icon_for(&exe, false)?);
        // 模拟旧版自带单一白图标，即使参数无变化也应修复。
        let old = inspect(&locations.desktop)?;
        let white = dir.join("chatgpt.ico");
        fs::write(&white, icon_for(&exe, false)?).unwrap();
        write(
            &locations.desktop,
            &render(&dir, Some(&old), &exe, &old.args, Some(&white))?,
        )?;
        assert_eq!(
            configure(
                &dir,
                &locations,
                &exe,
                45869,
                Mode::Maintain,
                &mut Changes::default()
            )?,
            2
        );
        assert_eq!(inspect(&locations.desktop)?.icon, desired);
        let old_bytes = fs::read(&locations.desktop).unwrap();
        assert_eq!(
            configure(
                &dir,
                &locations,
                &exe,
                45869,
                Mode::Maintain,
                &mut Changes::default()
            )?,
            2
        );
        assert_eq!(fs::read(&locations.desktop).unwrap(), old_bytes);
        let service = std::env::current_exe().unwrap();
        startup(&dir, &locations, &service, true, &mut Changes::default())?;
        assert!(locations.startup.exists());
        startup(&dir, &locations, &service, false, &mut Changes::default())?;
        assert!(!locations.startup.exists());
        for (_, file) in locations.entries() {
            let link = inspect(file)?;
            assert_eq!(link.path, windows::checked_alias(&exe)?);
            assert!(link.args.contains(windows::MAIN_MARKER));
        }
        restore(&dir, &locations, 45869)?;
        for ((_, from), (_, to)) in real.entries().into_iter().zip(locations.entries()) {
            assert_eq!(fs::read(from).unwrap(), fs::read(to).unwrap());
        }
        tmp.close().unwrap();
        Ok(())
    }
}

#[cfg(test)]
mod safeguards {
    use super::*;

    // 仅生成指向虚构商店版本的链接，所有文件均位于本轮临时目录。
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

    // 在临时目录中验证所有受管位置的迁移、事务回滚和卸载还原。
    fn migrate_managed_links(dir: &Path, exe: &Path) -> Result<()> {
        let (places, _) = locations(dir);
        let alias = windows::alias_path()?;
        let original = render(dir, None, exe, "", None)?;
        let args = arguments(45123);
        let legacy = render(dir, None, exe, &fixed_arguments(45123), Some(exe))?;
        for (key, path) in places.candidates() {
            fs::write(&path, &legacy).unwrap();
            fs::write(dir.join(format!("{key}.original")), &original).unwrap();
        }
        let mut changes = Changes::default();
        assert_eq!(
            check(dir, &places, &dir.join(SERVICE), 45123),
            (0, false, true)
        );
        assert_eq!(
            configure(dir, &places, exe, 45123, Mode::Maintain, &mut changes)?,
            6
        );
        for (_, path) in places.candidates() {
            let link = inspect(&path)?;
            assert_eq!(link.path, alias);
            assert_eq!(link.args, args);
        }
        changes.rollback()?;
        assert_eq!(fs::read(&places.desktop).unwrap(), legacy);
        maintain(dir, &places, exe, 45123)?;
        assert_eq!(
            check(dir, &places, &dir.join(SERVICE), 45123),
            (6, false, false)
        );
        configure(
            dir,
            &places,
            exe,
            45123,
            Mode::Fixed,
            &mut Changes::default(),
        )?;
        for (_, path) in places.candidates() {
            let link = inspect(&path)?;
            assert_eq!(link.path, alias);
            assert_eq!(link.args, fixed_arguments(45123));
        }
        maintain(dir, &places, exe, 45123)?;
        assert_eq!(inspect(&places.desktop)?.args, args);
        restore(dir, &places, 45123)?;
        for (_, path) in places.candidates() {
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        Ok(())
    }

    #[test]
    fn migrate_direct_shortcuts_to_alias() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let exe = Path::new(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_1.0.0.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
        );
        migrate_managed_links(temp.path(), exe)
    }

    #[test]
    #[ignore = "临时生成指向当前商店版本的链接，不读取或修改用户快捷方式"]
    fn real_alias_shortcuts() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let exe = windows::locate()?.exe;
        windows::checked_alias(&exe)?;
        migrate_managed_links(temp.path(), &exe)
    }

    #[test]
    fn discover_official_links_and_restore_or_rollback() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, exe) = locations(dir);
        let service = dir.join(SERVICE);
        let original = render(dir, None, &exe, "", None)?;
        let custom = render(dir, None, &exe, "--user-options", None)?;
        let desktop = places.desktop.with_file_name("Codex.lnk");
        let group = places.menu.with_file_name("OpenAI").join("ChatGPT.lnk");
        fs::write(&desktop, &original).unwrap();
        fs::write(&group, &original).unwrap();
        fs::write(&places.menu, &custom).unwrap();
        for fail in [true, false] {
            let mut changes = Changes::default();
            assert_eq!(
                configure(dir, &places, &exe, 45123, Mode::Install, &mut changes)?,
                2
            );
            startup(dir, &places, &service, true, &mut changes)?;
            assert_eq!(inspect(&desktop)?.path, windows::alias_path()?);
            assert_eq!(check(dir, &places, &service, 45123), (2, true, false));
            assert_eq!(check(dir, &places, &service, 45124), (0, true, false));
            assert!(!places.dedicated()[0].1.exists());
            if fail {
                changes.rollback()?;
            } else {
                startup(dir, &places, &service, false, &mut changes)?;
                restore(dir, &places, 45123)?;
            }
            assert_eq!(fs::read(&desktop).unwrap(), original);
            assert_eq!(fs::read(&group).unwrap(), original);
            assert_eq!(fs::read(&places.menu).unwrap(), custom);
            assert!(!dir.join("desktop-codex.original").exists());
            assert!(!places.startup.exists());
        }
        Ok(())
    }

    #[test]
    fn no_extra_icon_for_read_only_official_link() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, exe) = locations(dir);
        let original = render(dir, None, &exe, "", None)?;
        fs::write(&places.desktop, &original).unwrap();
        let permissions = fs::metadata(&places.desktop).unwrap().permissions();
        let mut protected = permissions.clone();
        protected.set_readonly(true);
        fs::set_permissions(&places.desktop, protected).unwrap();
        let mut changes = Changes::default();
        let result = configure(dir, &places, &exe, 45123, Mode::Install, &mut changes);
        fs::set_permissions(&places.desktop, permissions).unwrap();
        assert_eq!(result?, 0);
        assert!(places.dedicated().iter().all(|(_, path)| !path.exists()));
        changes.rollback()?;
        assert!(!dir.join("desktop-theme.created").exists());
        assert_eq!(fs::read(&places.desktop).unwrap(), original);
        Ok(())
    }

    #[test]
    fn dedicated_link_collision_repair_and_uninstall() -> Result<()> {
        let _com = Apartment::start()?;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let (places, exe) = locations(dir);
        let [(_, desktop), (key, menu)] = places.dedicated();
        let install = || {
            configure(
                dir,
                &places,
                &exe,
                45123,
                Mode::Install,
                &mut Changes::default(),
            )
        };
        assert_eq!(install()?, 0);
        maintain(dir, &places, &exe, 45123)?;
        assert!(!menu.exists() && !desktop.exists());
        fs::write(&desktop, b"other").unwrap();
        fs::write(&menu, b"also other").unwrap();
        assert_eq!(install()?, 0);
        assert_eq!(fs::read(&menu).unwrap(), b"also other");
        // 模拟旧安装留下的专用入口，继续支持还原，不补建已删除的文件。
        let legacy = || -> Result<()> {
            let bytes = render(dir, None, &exe, &arguments(45123), Some(&exe))?;
            fs::write(&menu, &bytes).unwrap();
            fs::write(dir.join(format!("{key}.created")), bytes).unwrap();
            Ok(())
        };
        legacy()?;
        assert_eq!(install()?, 1);
        assert_eq!(
            check(dir, &places, &dir.join(SERVICE), 45123),
            (1, false, false)
        );
        fs::remove_file(&menu).unwrap();
        maintain(dir, &places, &exe, 45123)?;
        assert_eq!(install()?, 0);
        assert!(!menu.exists());
        legacy()?;
        restore(dir, &places, 45123)?;
        assert!(!menu.exists());
        legacy()?;
        fs::write(&menu, b"user replacement").unwrap();
        restore(dir, &places, 45123)?;
        assert_eq!(fs::read(&menu).unwrap(), b"user replacement");
        assert_eq!(fs::read(&desktop).unwrap(), b"other");
        Ok(())
    }

    #[test]
    fn ignore_unrelated_links_and_startup_collisions() {
        let _com = Apartment::start().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let exe = std::env::current_exe().unwrap();
        let file = render(dir, None, &exe, "--other", None).unwrap();
        let places = Locations {
            desktop: dir.join("桌面.lnk"),
            menu: dir.join("菜单.lnk"),
            startup: dir.join("登录.lnk"),
        };
        fs::write(&places.desktop, &file).unwrap();
        fs::write(&places.startup, &file).unwrap();
        assert_eq!(
            configure(
                dir,
                &places,
                &exe,
                45678,
                Mode::Install,
                &mut Changes::default()
            )
            .unwrap(),
            0
        );
        assert!(startup(dir, &places, &exe, true, &mut Changes::default()).is_err());
        assert!(startup(dir, &places, &exe, false, &mut Changes::default()).is_err());
        assert_eq!(fs::read(places.desktop).unwrap(), file);
        assert_eq!(fs::read(places.startup).unwrap(), file);
        assert!(!dir.join("desktop.original").exists());
    }
}
