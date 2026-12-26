use crate::{Result, storage, windows};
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

// 初始化和释放都在同一线程上执行，避免与负责 WMI 的工作线程共用 COM 单元。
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

/// 仅处理当前用户桌面与程序菜单的固定入口，备份中不接受任意目标路径。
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
        // SAFETY: 普通链接沿用现有属性，商店项目改为真实的应用程序入口以传递启动参数。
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

/// 修改已核实的两个入口，修复模式只更新此前明确启用过的入口。
pub fn configure(
    dir: &Path,
    locations: &Locations,
    exe: &Path,
    port: u16,
    repair: bool,
) -> Result<usize> {
    let args = format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port} {}",
        windows::MAIN_MARKER
    );
    // 使用不同文件名使已缓存旧白图标的链接也能立即刷新。
    let light = light_taskbar();
    let cached = dir.join(if light {
        "chatgpt-light.ico"
    } else {
        "chatgpt-dark.ico"
    });
    let icon = if let Ok(bytes) = icon_for(exe, light) {
        if fs::read(&cached).as_deref().ok() != Some(bytes.as_slice()) {
            write(&cached, &bytes)?;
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
                write(&legacy, &bytes)?;
                notify(&legacy);
            }
        }
        cached.as_path()
    } else {
        exe
    };
    let mut count = 0;
    for (key, path) in locations.entries() {
        let backup = dir.join(format!("{key}.original"));
        if (repair && !backup.exists()) || !plain_file(path)? {
            continue;
        }
        let before = fs::read(path).map_err(|_| ERROR)?;
        let link = inspect(path)?;
        let official = link.packaged || windows::official_path(&link.path);
        if !official {
            continue;
        }
        if repair && link.path == exe && link.args == args && link.icon == icon {
            count += 1;
            continue;
        }
        if !(link.args.is_empty() || repair && link.args == args) {
            continue;
        }
        if !backup.exists() {
            write(&backup, &before)?;
        }
        let after = render(dir, Some(&link), exe, &args, Some(icon))?;
        if fs::read(path).ok().as_ref() != Some(&before) {
            return Err(CHANGED.into());
        }
        write(path, &after)?;
        notify(path);
        count += 1;
    }
    if count == 0 {
        return Err("未找到可配置的 ChatGPT 桌面或开始菜单入口，已保留原快捷方式。".into());
    }
    Ok(count)
}

/// 添加可见的当前用户登录启动项，遇到不属于本安装目录的同名文件时停止。
pub fn startup(dir: &Path, locations: &Locations, service: &Path, enable: bool) -> Result<()> {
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
        use std::io::Write;
        let mut out = fs::File::create_new(link).map_err(|_| ERROR)?;
        if out.write_all(&bytes).is_err() {
            drop(out);
            let _ = fs::remove_file(link);
            return Err(ERROR.into());
        }
    }
    Ok(())
}

/// 恢复时只撤销本服务自己的参数，不覆盖用户后来改过的其他入口。
pub fn restore(dir: &Path, locations: &Locations, port: u16) -> Result<()> {
    let args = format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port} {}",
        windows::MAIN_MARKER
    );
    for (key, path) in locations.entries() {
        let backup = dir.join(format!("{key}.original"));
        if !plain_file(&backup)? {
            continue;
        }
        if plain_file(path)? {
            let current = inspect(path)?;
            if current.args == args && windows::official_path(&current.path) {
                let original = inspect(&backup)?;
                if !original.args.is_empty()
                    || !(original.packaged || windows::official_path(&original.path))
                {
                    return Err(CHANGED.into());
                }
                if original.packaged || original.path == current.path {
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
        assert_eq!(configure(&dir, &locations, &exe, 45869, false)?, 2);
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
        assert_eq!(configure(&dir, &locations, &exe, 45869, true)?, 2);
        assert_eq!(inspect(&locations.desktop)?.icon, desired);
        let old_bytes = fs::read(&locations.desktop).unwrap();
        assert_eq!(configure(&dir, &locations, &exe, 45869, true)?, 2);
        assert_eq!(fs::read(&locations.desktop).unwrap(), old_bytes);
        let service = std::env::current_exe().unwrap();
        startup(&dir, &locations, &service, true)?;
        assert!(locations.startup.exists());
        startup(&dir, &locations, &service, false)?;
        assert!(!locations.startup.exists());
        for (_, file) in locations.entries() {
            let link = inspect(file)?;
            assert_eq!(link.path, exe);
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
        assert!(configure(dir, &places, &exe, 45678, false).is_err());
        assert!(startup(dir, &places, &exe, true).is_err());
        assert!(startup(dir, &places, &exe, false).is_err());
        assert_eq!(fs::read(places.desktop).unwrap(), file);
        assert_eq!(fs::read(places.startup).unwrap(), file);
        assert!(!dir.join("desktop.original").exists());
    }
}
