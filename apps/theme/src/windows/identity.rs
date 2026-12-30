//! 只接受当前用户、当前商店版本的 ChatGPT 主应用。别名检查与运行中进程核验互相独立。
use super::{FAMILY, official_path, processes::image};
use crate::{Result, links};
use std::{
    fs,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE},
    Storage::{
        FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
        },
        Packaging::Appx::{GetApplicationUserModelId, GetPackageFullName},
    },
    System::{IO::DeviceIoControl, Ioctl::FSCTL_GET_REPARSE_POINT},
};

const APP: &str = "OpenAI.Codex_2p2nqsd0c76g0!App";
const ALIAS_ERROR: &str =
    "官方 chatgpt-desktop.exe 别名缺失或不匹配，请检查 Windows 应用执行别名并修复商店应用。";
pub const IDENTITY_ERROR: &str = "ChatGPT 进程缺少正确的商店包身份或主应用标识，已暂停自动连接。请完全退出后从开始菜单启动 ChatGPT。";

fn file_id(file: &fs::File) -> Option<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: 句柄在查询期间存活，输出结构及长度与 FileIdInfo 对应。
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    (ok != 0).then_some((info.VolumeSerialNumber, info.FileId.Identifier))
}

// 允许系统通过目录联接跨盘安装。跟随联接，只查询元数据，同时持有两个句柄以免文件 ID 被复用。
fn same_file(a: &Path, b: &Path) -> bool {
    let open = |path: &Path| fs::File::options().access_mode(0).open(path);
    let (Ok(a), Ok(b)) = (open(a), open(b)) else {
        return false;
    };
    file_id(&a).is_some_and(|id| file_id(&b) == Some(id))
}

// 路径不同时仅允许商店根目录不同，不能把任意命令行当作路径打开，也不能跨包版本复用。
fn store_image(path: &Path) -> Option<&Path> {
    if !official_path(path) {
        return None;
    }
    // 相对于 WindowsApps 的完整包名、app 目录和映像名。
    path.strip_prefix(path.ancestors().nth(3)?).ok()
}

pub(super) fn same_executable(a: &Path, b: &Path) -> bool {
    if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
        return true;
    }
    let (Some(left), Some(right)) = (store_image(a), store_image(b)) else {
        return false;
    };
    left.as_os_str().eq_ignore_ascii_case(right.as_os_str()) && same_file(a, b)
}

/// 只使用指定包族的用户级别名，不从 PATH 搜索同名文件。
pub fn alias_path() -> Result<PathBuf> {
    Ok(
        links::known_folder(&windows_api::Win32::UI::Shell::FOLDERID_LocalAppData)?
            .join("Microsoft")
            .join("WindowsApps")
            .join(FAMILY)
            .join("chatgpt-desktop.exe"),
    )
}

// AppExecLink 数据由版本号和多个以零结尾的 UTF-16 字段组成，未知布局拒绝使用。
fn points_to(data: &[u8], exe: &Path) -> bool {
    if data.len() < 14
        || !data.len().is_multiple_of(2)
        || data[..4] != 0x8000001bu32.to_le_bytes()
        || usize::from(u16::from_le_bytes([data[4], data[5]])) != data.len() - 8
        || data[8..12] != 3u32.to_le_bytes()
    {
        return false;
    }
    let units = data[12..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect::<Vec<_>>();
    let Ok(text) = String::from_utf16(&units) else {
        return false;
    };
    let mut fields = text.split('\0');
    text.ends_with('\0')
        && fields.next() == Some(FAMILY)
        && fields.next() == Some(APP)
        && fields
            .next()
            .is_some_and(|s| same_executable(Path::new(s), exe))
}

/// 不跟随重解析点，读取别名本身并核对官方包族、应用标识和已登记的映像。
pub fn checked_alias(exe: &Path) -> Result<PathBuf> {
    let path = alias_path()?;
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
        .map_err(|_| ALIAS_ERROR)?;
    let mut data = [0u8; 16384];
    let mut written = 0;
    // SAFETY: 同步查询，不传输入缓冲区；只解析实际返回的字节。
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_GET_REPARSE_POINT,
            ptr::null(),
            0,
            data.as_mut_ptr().cast(),
            data.len() as u32,
            &mut written,
            ptr::null_mut(),
        )
    };
    if ok == 0
        || !official_path(exe)
        || !data
            .get(..written as usize)
            .is_some_and(|b| points_to(b, exe))
    {
        return Err(ALIAS_ERROR.into());
    }
    Ok(path)
}

// 完整包名必须与安装目录一致；同一映像还承载 Skydive，必须同时验证 AUMID。
pub(super) fn matches(handle: HANDLE, exe: &Path) -> bool {
    let Some(package) = exe
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
    else {
        return false;
    };
    if !official_path(exe) || !image(handle).is_some_and(|p| same_executable(&p, exe)) {
        return false;
    }
    let mut buf = [0u16; 256];
    for (key, query) in [
        (
            package,
            GetPackageFullName as unsafe extern "system" fn(_, _, _) -> _,
        ),
        (APP, GetApplicationUserModelId),
    ] {
        let mut len = buf.len() as u32;
        // SAFETY: 两个接口均使用 UTF-16 字符数，成功长度包含末尾的零。
        if unsafe { query(handle, &mut len, buf.as_mut_ptr()) } != ERROR_SUCCESS
            || len as usize != key.len() + 1
            || !buf[..key.len()].iter().copied().eq(key.encode_utf16())
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_identity_requires_the_same_file_and_two_successful_queries() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("ChatGPT.exe");
        let link = dir.path().join("link.exe");
        let copy = dir.path().join("copy.exe");
        assert!(!same_file(&image, &link));
        fs::write(&image, b"test").unwrap();
        assert!(!same_file(&image, &link));
        fs::hard_link(&image, &link).unwrap();
        fs::copy(&image, &copy).unwrap();
        assert!(same_file(&image, &link));
        assert!(!same_file(&image, &copy));
    }

    #[test]
    fn store_roots_may_differ_but_the_package_and_image_must_match() {
        let relative = Path::new(r"OpenAI.Codex_1.2.3.4_x64__2p2nqsd0c76g0\app\ChatGPT.exe");
        let registered = Path::new(r"C:\Program Files\WindowsApps").join(relative);
        let installed = Path::new(r"D:\WindowsApps").join(relative);
        assert_eq!(store_image(&registered), Some(relative));
        assert_eq!(store_image(&installed), Some(relative));
        // 两条虚构路径的包名和映像名相同，不能仅凭后缀认定是同一文件。
        assert!(!same_executable(&registered, &installed));
        assert!(store_image(&Path::new(r"C:\Temp").join(relative)).is_none());
        assert!(!same_executable(
            &registered,
            &installed.with_file_name("Codex.exe")
        ));
        assert!(!same_executable(&registered, Path::new("ChatGPT.exe")));
    }

    #[test]
    fn rejects_other_aliases_and_stale_versions() {
        let exe = Path::new(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_1.2.3.4_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
        );
        let data = |app: &str, path: &str| {
            let mut bytes = vec![27, 0, 0, 128, 0, 0, 0, 0, 3, 0, 0, 0];
            bytes.extend(
                format!("{FAMILY}\0{app}\0{path}\x000\0")
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            );
            let size = (bytes.len() - 8) as u16;
            bytes[4..6].copy_from_slice(&size.to_le_bytes());
            bytes
        };
        let path = exe.to_str().unwrap();
        let valid = data(APP, path);
        assert!(points_to(&valid, exe));
        assert!(!points_to(&valid[..valid.len() - 2], exe));
        assert!(!points_to(&data(&format!("{FAMILY}!Skydive"), path), exe));
        assert!(!points_to(
            &data(APP, &path.replace("1.2.3.4", "1.2.3.5")),
            exe
        ));
        assert!(!points_to(&[], exe));
    }
}
