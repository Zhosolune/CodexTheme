//! 只管理当前用户 Run 下属于本安装目录的一条登录命令。
use crate::Result;
use std::{os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE,
        },
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
    },
    core::w,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CONFLICT: &str = "登录项 CodexThemeService 已指向其他命令，已保留原值。";
const ERROR: &str = "无法访问当前用户的登录启动项，请检查注册表权限。";

/// 保存本次安装的完整命令，卸载和事务撤销均须再次比对。
pub(crate) struct Login {
    key: Vec<u16>,
    command: Vec<u16>,
}

#[derive(PartialEq)]
enum State {
    Missing,
    Ours,
    Other,
}

impl Login {
    /// Run 最长 260 个字符。始终使用带引号的绝对路径，不通过命令解释器。
    pub(crate) fn new(service: &Path) -> Result<Self> {
        let mut command = vec![b'"' as u16];
        command.extend(service.as_os_str().encode_wide());
        if !service.is_absolute() || command[1..].iter().any(|c| matches!(c, 0 | 34)) {
            return Err("服务路径无效。".into());
        }
        command.push(b'"' as u16);
        if command.len() > 260 {
            return Err("登录命令超过 260 个字符，请使用更短的安装路径。".into());
        }
        command.push(0);
        #[cfg(test)]
        let test_key = service
            .parent()
            .and_then(crate::integration::test_host::path);
        #[cfg(test)]
        let name = test_key.as_deref().unwrap_or(RUN);
        #[cfg(not(test))]
        let name = RUN;
        Ok(Self {
            key: name.encode_utf16().chain([0]).collect(),
            command,
        })
    }

    // 不展开环境变量，也不把其他值类型或超长命令当作缺失。
    fn state(&self) -> Result<State> {
        let mut data = [0u16; 261];
        let mut size = size_of_val(&data) as u32;
        // SAFETY: 输入字符串均以零结尾，缓冲区大小按字节传递。
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.key.as_ptr(),
                w!("CodexThemeService"),
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => Ok(State::Missing),
            ERROR_SUCCESS
                if size as usize == self.command.len() * 2
                    && data[..self.command.len()] == self.command =>
            {
                Ok(State::Ours)
            }
            ERROR_SUCCESS | ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE => Ok(State::Other),
            _ => Err(ERROR.into()),
        }
    }

    /// 只读检查，不创建注册表键。
    pub(crate) fn matches(&self) -> Result<bool> {
        Ok(self.state()? == State::Ours)
    }

    /// 返回本次是否创建了登录项，修复时复用已有的相同命令。
    pub(crate) fn ensure(&self) -> Result<bool> {
        match self.state()? {
            State::Ours => return Ok(false),
            State::Other => return Err(CONFLICT.into()),
            State::Missing => {}
        }
        // SAFETY: 命令包含 UTF-16 终止符，长度在构造时已受限。
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                self.key.as_ptr(),
                w!("CodexThemeService"),
                REG_SZ,
                self.command.as_ptr().cast(),
                (self.command.len() * 2) as u32,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(ERROR.into());
        }
        Ok(true)
    }

    /// 仅删除目标与本安装完全一致的值，保留整个 Run 键及其他命令。
    pub(crate) fn remove(&self) -> Result<()> {
        match self.state()? {
            State::Missing => return Ok(()),
            State::Other => return Err(CONFLICT.into()),
            State::Ours => {}
        }
        // SAFETY: 只向固定登录项传递以零结尾的键名和值名。
        match unsafe {
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                self.key.as_ptr(),
                w!("CodexThemeService"),
            )
        } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            _ => Err(ERROR.into()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::changes::Changes;
    use windows_sys::Win32::System::Registry::{
        KEY_SET_VALUE, REG_OPTION_VOLATILE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW,
    };

    #[test]
    fn quoted_absolute_command_and_limit() {
        let exe = Path::new(r"C:\主题 服务\CodexThemeService.exe");
        let value = Login::new(exe).unwrap();
        assert_eq!(
            String::from_utf16(&value.command).unwrap(),
            format!("\"{}\"\0", exe.display())
        );
        assert!(Login::new(Path::new("relative.exe")).is_err());
        assert!(Login::new(Path::new(&format!(r"C:\{}.exe", "x".repeat(252)))).is_err());
    }

    // 测试只打开唯一的临时易失键，不读写真实 Run。
    pub(crate) struct TestKey(Vec<u16>);
    impl TestKey {
        pub(crate) fn create() -> Self {
            let key: Vec<u16> = format!(r"Software\CodexThemeTest-{}", uuid::Uuid::new_v4())
                .encode_utf16()
                .chain([0])
                .collect();
            let mut raw = ptr::null_mut();
            let mut disposition = 0;
            unsafe {
                assert_eq!(
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        key.as_ptr(),
                        0,
                        ptr::null(),
                        REG_OPTION_VOLATILE,
                        KEY_SET_VALUE,
                        ptr::null(),
                        &mut raw,
                        &mut disposition
                    ),
                    ERROR_SUCCESS
                );
                RegCloseKey(raw);
            }
            assert_eq!(disposition, 1);
            Self(key)
        }

        pub(crate) fn login(&self, service: &Path) -> Login {
            let mut login = Login::new(service).unwrap();
            login.key.clone_from(&self.0);
            login
        }
    }
    impl Drop for TestKey {
        fn drop(&mut self) {
            let status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr()) };
            if !std::thread::panicking() {
                assert_eq!(status, ERROR_SUCCESS);
            }
        }
    }

    #[test]
    #[ignore = "只在随机易失测试键验证真实注册表 API，需允许创建临时键"]
    fn volatile_login_install_repair_conflict_and_rollback() -> Result<()> {
        let key = TestKey::create();
        let ours = || key.login(Path::new(r"C:\主题 服务\CodexThemeService.exe"));
        let other = key.login(Path::new(r"D:\另一份\CodexThemeService.exe"));
        let mut changes = Changes::default();
        assert!(!ours().matches()?);
        changes.register(ours())?;
        assert!(ours().matches()?);
        let mut repair = Changes::default();
        repair.register(ours())?;
        repair.rollback()?;
        assert!(ours().matches()?);
        assert!(other.ensure().is_err());
        assert!(other.remove().is_err());
        changes.rollback()?;
        assert!(!ours().matches()?);
        let mut changes = Changes::default();
        changes.register(ours())?;
        ours().remove()?;
        other.ensure()?;
        assert!(changes.rollback().is_err());
        assert!(other.matches()?);
        other.remove()
    }
}
