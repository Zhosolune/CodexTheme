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
        FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
        Packaging::Appx::{GetApplicationUserModelId, GetPackageFullName},
    },
    System::{IO::DeviceIoControl, Ioctl::FSCTL_GET_REPARSE_POINT},
};

const APP: &str = "OpenAI.Codex_2p2nqsd0c76g0!App";
const ALIAS_ERROR: &str =
    "官方 chatgpt-desktop.exe 别名缺失或不匹配，请检查 Windows 应用执行别名并修复商店应用。";
pub const IDENTITY_ERROR: &str = "ChatGPT 进程缺少正确的商店包身份或主应用标识，已暂停联动。请完全退出后从原版图标或修复后的入口启动。";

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
            .is_some_and(|s| s.eq_ignore_ascii_case(&exe.to_string_lossy()))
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
    if !official_path(exe)
        || !image(handle).is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(exe.as_os_str()))
    {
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
