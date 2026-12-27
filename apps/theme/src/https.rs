//! 仅用于发行检查。使用 Windows 自带的证书验证，禁用自动跳转。
use crate::Result;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use url::Url;
use windows_sys::Win32::Networking::WinHttp::*;

const NETWORK: &str = "无法连接 GitHub Releases，请检查网络或使用离线安装包。";
const SOURCE: &str = "拒绝非预期的发行来源。";

struct Handle(*mut c_void);
impl Handle {
    fn new(value: *mut c_void) -> Result<Self> {
        if value.is_null() {
            Err(NETWORK.into())
        } else {
            Ok(Self(value))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: 仅接管成功创建的同步句柄，按逆序各释放一次。
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// 仅允许 API 返回的资产跳转至 GitHub 发行文件服务器，保留签名查询串。
fn allowed(url: &Url, redirect: bool) -> bool {
    let host = if redirect {
        "release-assets.githubusercontent.com"
    } else {
        "api.github.com"
    };
    url.scheme() == "https"
        && url.host_str() == Some(host)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

/// 获取固定 GitHub API 地址，二进制资产最多接受一次受控跳转。
pub(crate) fn get(address: &str, limit: usize, binary: bool) -> Result<Vec<u8>> {
    let mut url = Url::parse(address).map_err(|_| SOURCE)?;
    let start = Instant::now();
    // SAFETY: 所有 UTF-16 参数均有终止符，输出长度以字节计，缓冲区在同步调用期间保持有效。
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("CodexTheme-Updater").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 8000, 8000, 10000, 15000) == 0 {
            return Err(NETWORK.into());
        }
        for redirect in [false, true] {
            if !allowed(&url, redirect) {
                return Err(SOURCE.into());
            }
            let host = wide(url.host_str().ok_or(SOURCE)?);
            let conn = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
            let path = wide(&url[url::Position::BeforePath..]);
            let req = Handle::new(WinHttpOpenRequest(
                conn.0,
                null(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            let accept = wide(if binary {
                "Accept: application/octet-stream\r\n"
            } else {
                "Accept: application/vnd.github+json\r\n"
            });
            if WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                4,
            ) == 0
                || WinHttpSendRequest(
                    req.0,
                    accept.as_ptr(),
                    (accept.len() - 1) as u32,
                    null(),
                    0,
                    0,
                    0,
                ) == 0
                || WinHttpReceiveResponse(req.0, null_mut()) == 0
            {
                return Err(NETWORK.into());
            }
            let mut status = 0u32;
            let mut len = 4;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            ) == 0
            {
                return Err(NETWORK.into());
            }
            if status == 302 && binary && !redirect {
                let mut location = [0u16; 8192];
                len = size_of_val(&location) as u32;
                if WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    location.as_mut_ptr().cast(),
                    &mut len,
                    null_mut(),
                ) == 0
                {
                    return Err(SOURCE.into());
                }
                let value =
                    String::from_utf16(&location[..len as usize / 2]).map_err(|_| SOURCE)?;
                url = Url::parse(&value).map_err(|_| SOURCE)?;
                continue;
            }
            if status == 404 && !binary && url.path().ends_with("/releases/latest") {
                return Err("尚未找到公开的正式发行版。当前安装可以继续使用。".into());
            }
            if status != 200 {
                return Err(format!("GitHub Releases 返回 HTTP {status}，请稍后重试。"));
            }
            let mut data = Vec::new();
            let mut buf = [0u8; 32768];
            loop {
                let mut n = 0;
                if start.elapsed() > Duration::from_secs(120)
                    || WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)
                        == 0
                {
                    return Err(NETWORK.into());
                }
                if n == 0 {
                    return Ok(data);
                }
                if data.len() + n as usize > limit {
                    return Err("发行数据超出大小限制。".into());
                }
                data.extend_from_slice(&buf[..n as usize]);
            }
        }
    }
    Err(SOURCE.into())
}

#[test]
fn only_github_asset_redirects() {
    let check = |s| allowed(&Url::parse(s).unwrap(), true);
    assert!(check(
        "https://release-assets.githubusercontent.com/a?sig=x"
    ));
    for url in [
        "http://release-assets.githubusercontent.com/a",
        "https://release-assets.githubusercontent.com.evil.test/a",
        "https://user@release-assets.githubusercontent.com/a",
        "https://release-assets.githubusercontent.com:444/a",
        "https://api.github.com/",
    ] {
        assert!(!check(url))
    }
}
