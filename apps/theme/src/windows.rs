use std::{
    collections::HashSet,
    env,
    net::{Ipv4Addr, Ipv6Addr},
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process, ptr, slice,
};

use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LocalFree, WAIT_TIMEOUT},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    System::Threading::{PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::Shell::CommandLineToArgvW,
};

use crate::{Result, target::Target};
mod identity;
mod launch;
pub use identity::{IDENTITY_ERROR, alias_path, checked_alias};
mod processes;
pub use launch::{StartMenu, last_launch};

const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
const MISSING: &str = "未找到 Microsoft Store 安装的 OpenAI.Codex，请确认已安装桌面版。";
const QUERY: &str = "无法核实主题服务进程，请检查 Windows 进程查询权限。";
pub(crate) const MAIN_MARKER: &str = "--codex-theme-studio-main";
pub const MAIN_BUSY: &str =
    "主窗口已在运行，但未开启联动。请等任务结束后完全退出 ChatGPT（含托盘），再从原版图标打开。";
pub const PARENT_BUSY: &str = "正在等待启动程序退出。";

/// 来自当前用户已注册的应用包，排除同名命令行工具。
#[derive(Clone)]
pub struct Installation {
    pub exe: PathBuf,
    pub version: String,
}

// 只接受 Store 安装根目录下的主包；数值版本用于选择最新可用安装。
fn package_version(path: &str) -> Option<[u16; 4]> {
    let lower = path.to_ascii_lowercase();
    let (prefix, name) = lower.rsplit_once('\\')?;
    if !prefix.as_bytes().first()?.is_ascii_alphabetic()
        || !matches!(
            &prefix[1..],
            r":\program files\windowsapps" | r":\windowsapps"
        )
    {
        return None;
    }
    let (version, arch) = name
        .strip_prefix("openai.codex_")?
        .strip_suffix("__2p2nqsd0c76g0")?
        .split_once('_')?;
    if !matches!(arch, "x64" | "x86" | "arm64") {
        return None;
    }
    version
        .split('.')
        .map(str::parse)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?
        .try_into()
        .ok()
}

/// 通过包族获取系统登记的完整安装路径，不依赖 PowerShell 或 PATH。
pub fn locate() -> Result<Installation> {
    let family: Vec<u16> = FAMILY.encode_utf16().chain([0]).collect();
    let (mut count, mut size) = (0, 0);
    // SAFETY: 首次查询需要的元素数；第二次传入等长的指针数组和 UTF-16 缓冲区。
    let first = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
        )
    };
    if first != ERROR_INSUFFICIENT_BUFFER {
        return Err(MISSING.into());
    }
    let mut names = vec![ptr::null_mut(); count as usize];
    let mut buffer = vec![0u16; size as usize];
    let status = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            names.as_mut_ptr(),
            &mut size,
            buffer.as_mut_ptr(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(MISSING.into());
    }
    let mut packages = Vec::new();
    for name in names.into_iter().take(count as usize) {
        // SAFETY: 包名指向上面的存活缓冲区，长度包含末尾空字符。
        let mut len = 0;
        if unsafe { GetPackagePathByFullName(name, &mut len, ptr::null_mut()) }
            != ERROR_INSUFFICIENT_BUFFER
        {
            continue;
        }
        let mut root = vec![0u16; len as usize];
        if unsafe { GetPackagePathByFullName(name, &mut len, root.as_mut_ptr()) } != ERROR_SUCCESS
            || len == 0
        {
            continue;
        }
        let path = String::from_utf16_lossy(&root[..len as usize - 1]);
        if let Some(version) = package_version(&path) {
            packages.push((version, PathBuf::from(path).join("app")));
        }
    }
    packages.sort_unstable();
    for (version, folder) in packages.into_iter().rev() {
        for exe in ["ChatGPT.exe", "Codex.exe"] {
            let exe = folder.join(exe);
            if exe.is_file() {
                return Ok(Installation {
                    exe,
                    version: version.map(|v| v.to_string()).join("."),
                });
            }
        }
    }
    Err(MISSING.into())
}

// 系统监听表可能在两次调用间增长，按返回长度重试。仅查询监听者，不读取连接内容。
fn listeners(family: u16) -> Result<Vec<u32>> {
    let mut size = 0;
    for _ in 0..4 {
        let mut words = vec![0u32; (size as usize).div_ceil(4)];
        let buffer = if words.is_empty() {
            ptr::null_mut()
        } else {
            words.as_mut_ptr().cast()
        };
        // SAFETY: 返回缓冲区按 DWORD 对齐，长度参数单位为字节。
        let code = unsafe {
            GetExtendedTcpTable(
                buffer,
                &mut size,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match code {
            ERROR_INSUFFICIENT_BUFFER => continue,
            ERROR_SUCCESS if !words.is_empty() => return Ok(words),
            _ => break,
        }
    }
    Err("无法核实本机监听端口。".into())
}

/// 必须存在目标进程的 IPv4 本机监听，且同一端口不允许该进程对外监听。
pub fn owns_port(port: u16, pid: u32) -> Result<bool> {
    with_listeners(|v4, v6| owns_loopback_port(port, pid, v4, v6))
}

// 两张表使用同一轮采样，发现端口与后续复核遵循相同的地址限制。
fn with_listeners<T>(
    inspect: impl FnOnce(&[MIB_TCPROW_OWNER_PID], &[MIB_TCP6ROW_OWNER_PID]) -> T,
) -> Result<T> {
    let v4 = listeners(AF_INET)?;
    let v6 = listeners(AF_INET6)?;
    // SAFETY: 两种表头均为一个 DWORD，行结构仅含字节和 DWORD，按实际分配容量限制行数。
    let count4 = (v4.len() - 1) * 4 / size_of::<MIB_TCPROW_OWNER_PID>();
    let count6 = (v6.len() - 1) * 4 / size_of::<MIB_TCP6ROW_OWNER_PID>();
    if v4[0] as usize > count4 || v6[0] as usize > count6 {
        return Err("本机监听表不完整。".into());
    }
    let rows4 = unsafe {
        slice::from_raw_parts(
            v4[1..].as_ptr().cast::<MIB_TCPROW_OWNER_PID>(),
            v4[0] as usize,
        )
    };
    let rows6 = unsafe {
        slice::from_raw_parts(
            v6[1..].as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>(),
            v6[0] as usize,
        )
    };
    Ok(inspect(rows4, rows6))
}

// 只接受已核验主进程唯一的 IPv4 回环监听。遇到歧义不逐端口探测，也不采信旧配置文件。
fn dynamic_port(
    pid: u32,
    v4: &[MIB_TCPROW_OWNER_PID],
    v6: &[MIB_TCP6ROW_OWNER_PID],
) -> Result<u16> {
    let mut ports = v4
        .iter()
        .filter(|r| {
            r.dwOwningPid == pid && r.dwLocalAddr.to_ne_bytes() == Ipv4Addr::LOCALHOST.octets()
        })
        .map(|r| u16::from_be(r.dwLocalPort as u16));
    let port = ports.next().ok_or("正在等待 ChatGPT 发布动态调试端口。")?;
    if port == 0 || ports.any(|p| p != port) || !owns_loopback_port(port, pid, v4, v6) {
        return Err("无法唯一确认 ChatGPT 的本机调试端口，已暂停连接。".into());
    }
    Ok(port)
}

// 独立判断监听表，测试非回环地址时无需打开外部端口。
fn owns_loopback_port(
    port: u16,
    pid: u32,
    rows4: &[MIB_TCPROW_OWNER_PID],
    rows6: &[MIB_TCP6ROW_OWNER_PID],
) -> bool {
    let mut found = false;
    for row in rows4 {
        if u16::from_be(row.dwLocalPort as u16) == port {
            if row.dwOwningPid != pid {
                if row.dwLocalAddr == 0
                    || row.dwLocalAddr.to_ne_bytes() == Ipv4Addr::LOCALHOST.octets()
                {
                    return false;
                }
                continue;
            }
            if row.dwLocalAddr.to_ne_bytes() != Ipv4Addr::LOCALHOST.octets() {
                return false;
            }
            found = true;
        }
    }
    found
        && !rows6.iter().any(|r| {
            r.dwOwningPid == pid
                && u16::from_be(r.dwLocalPort as u16) == port
                && r.ucLocalAddr != Ipv6Addr::LOCALHOST.octets()
        })
}

/// 通过进程句柄检测退出，避免 PID 被系统复用后误连其他应用。
pub struct Instance {
    pub pid: u32,
    pub port: u16,
    installation: Option<u16>,
    handle: OwnedHandle,
}

impl Instance {
    /// 持有进程句柄，用于生命周期和包身份核验。
    pub fn attach(pid: u32, port: u16) -> Result<Self> {
        Ok(Self {
            pid,
            port,
            installation: None,
            handle: processes::open(pid, PROCESS_SYNCHRONIZE).ok_or(QUERY)?,
        })
    }

    /// 从同一个已核验商店主进程的监听表发现端口，持有进程句柄直至连接结束。
    pub fn dynamic(pid: u32, installation: u16, exe: &Path) -> Result<Self> {
        let mut client = Self::attach(pid, 0)?;
        if installation == 0 || !client.packaged(exe) {
            return Err(IDENTITY_ERROR.into());
        }
        client.port = with_listeners(|v4, v6| dynamic_port(pid, v4, v6))??;
        client.installation = Some(installation);
        if !client.verified()? {
            return Err("发现动态端口时客户端已退出或监听已变更。".into());
        }
        Ok(client)
    }

    /// 旧版固定端口兼作安装标识，新版从启动参数取得标识，绝不拿随机端口代替。
    pub fn belongs_to(&self, installation: u16) -> bool {
        installation != 0 && self.installation.unwrap_or(self.port) == installation
    }

    /// 区分动态连接与升级前仍在运行的固定端口窗口。
    pub fn is_dynamic(&self) -> bool {
        self.installation.is_some()
    }

    /// 核对同一个存活进程的映像、完整包名和主应用标识。
    pub fn packaged(&self, exe: &Path) -> bool {
        self.running() && identity::matches(self.handle.as_raw_handle(), exe) && self.running()
    }

    /// 非阻塞检查受管实例的生命周期。
    pub fn running(&self) -> bool {
        // SAFETY: 句柄在调用期间由实例持有。
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    /// 每次访问调试接口前核实回环端口的进程归属。
    pub fn verified(&self) -> Result<bool> {
        Ok(self.running() && owns_port(self.port, self.pid)? && self.running())
    }
}

// 用系统规则拆分带引号和空格的参数，拒绝无法识别的命令行。
fn arguments(line: &str) -> Option<Vec<String>> {
    if line.is_empty() {
        return None;
    }
    let wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut count = 0;
    // SAFETY: 输入以 NUL 结束，系统返回 count 个 NUL 结尾的字符串，复制后统一释放。
    let args = unsafe {
        let raw = CommandLineToArgvW(wide.as_ptr(), &mut count);
        if raw.is_null() {
            return None;
        }
        let result: Vec<_> = slice::from_raw_parts(raw, count as usize)
            .iter()
            .skip(1)
            .map(|&arg| {
                let mut len = 0;
                while *arg.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(slice::from_raw_parts(arg, len))
            })
            .collect();
        LocalFree(raw.cast());
        result
    };
    Some(args)
}

// 旧版携带实际端口，新版只携带安装标识。
#[derive(Debug, PartialEq)]
enum Endpoint {
    Fixed(u16),
    Dynamic(u16),
}

// 独立目标必须匹配专属目录。主目标需要主题服务标记且不能指定独立数据目录。
fn managed_port(line: &str, target: Target, profile: &Path) -> Result<Option<Endpoint>> {
    let args = arguments(line).ok_or(QUERY)?;
    if args
        .iter()
        .any(|v| v.starts_with("--type=") || v == "--type")
    {
        return Ok(None);
    }
    let single = |prefix: &str| {
        let mut matches = args.iter().filter_map(|s| s.strip_prefix(prefix));
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    };
    let main = args.iter().filter(|v| v.as_str() == MAIN_MARKER).count();
    let has_profile = args
        .iter()
        .any(|v| v == "--user-data-dir" || v.starts_with("--user-data-dir="));
    match target {
        Target::Independent => {
            if main != 0
                || !single("--user-data-dir=")
                    .is_some_and(|v| v.eq_ignore_ascii_case(&profile.to_string_lossy()))
            {
                return Ok(None);
            }
        }
        Target::Main => {
            if has_profile {
                return Ok(None);
            }
            if main != 1 {
                return Err(MAIN_BUSY.into());
            }
        }
    }
    let number = |s: &str| {
        s.parse::<u16>()
            .ok()
            .filter(|n| *n > 0 && n.to_string() == s)
    };
    let endpoint = match single("--remote-debugging-port=") {
        Some("0") if target == Target::Main => single("--codex-theme-install=")
            .and_then(number)
            .map(Endpoint::Dynamic),
        Some(s) if !args.iter().any(|a| a.starts_with("--codex-theme-install=")) => {
            number(s).map(Endpoint::Fixed)
        }
        _ => None,
    };
    if single("--remote-debugging-address=") != Some("127.0.0.1")
        || endpoint.is_none()
        || args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--remote-debugging-address"
                    | "--remote-debugging-port"
                    | "--codex-theme-install"
                    | "--remote-debugging-pipe"
            )
        })
    {
        return if target == Target::Main {
            Err(MAIN_BUSY.into())
        } else {
            Ok(None)
        };
    }
    Ok(endpoint)
}

/// 仅接受正式商店包内的应用主程序，兼容上个版本遗留的快捷方式。
pub fn official_path(path: &Path) -> bool {
    path.file_name().is_some_and(|s| {
        s.eq_ignore_ascii_case("ChatGPT.exe") || s.eq_ignore_ascii_case("Codex.exe")
    }) && path.parent().is_some_and(|dir| {
        dir.file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("app"))
            && dir
                .parent()
                .is_some_and(|root| package_version(&root.to_string_lossy()).is_some())
    })
}

// 沿用 Node.js 版 homedir() 下的路径，避免 LOCALAPPDATA 重定向后误建新配置。
fn client_folder() -> Result<PathBuf> {
    let home = env::home_dir().ok_or("未找到 Windows 用户目录。")?;
    Ok(home.join("AppData").join("Local").join("CodexThemeStudio"))
}

/// 只复用同一桌面会话内符合所选配置的实例，绝不跨目标回退。
pub fn existing(exe: &Path, target: Target) -> Result<Option<Instance>> {
    find_instance(
        exe,
        target,
        &client_folder()?.join("Profile"),
        processes::capture(None)?,
    )
}

// 普通主窗口已运行时，启动第二个进程不会为原窗口补上调试端口。只提示，不代为退出。
fn find_instance(
    exe: &Path,
    target: Target,
    profile: &Path,
    snapshot: processes::Snapshot,
) -> Result<Option<Instance>> {
    let mut id = process::id();
    let mut parents = HashSet::new();
    while let Some(&parent) = snapshot.parents.get(&id) {
        if !parents.insert(id) {
            break;
        }
        id = parent;
    }
    let mut found = None;
    for app in snapshot.clients {
        if !app
            .executable_path
            .is_some_and(|s| identity::same_executable(Path::new(&s), exe))
        {
            continue;
        }
        let endpoint = managed_port(app.command_line.as_deref().ok_or(QUERY)?, target, profile);
        if target == Target::Main
            && endpoint.as_ref().is_err_and(|e| e == MAIN_BUSY)
            && !Instance::attach(app.process_id, 0)?.packaged(exe)
        {
            return Err(IDENTITY_ERROR.into());
        }
        if let Some(endpoint) = endpoint? {
            if parents.contains(&app.process_id) {
                return Err(PARENT_BUSY.into());
            }
            if found.is_some() {
                return Err("检测到多个匹配实例，无法安全选择窗口。".into());
            }
            found = Some(match endpoint {
                Endpoint::Dynamic(id) => Instance::dynamic(app.process_id, id, exe)?,
                Endpoint::Fixed(port) => {
                    let instance = Instance::attach(app.process_id, port)?;
                    if target == Target::Main && !instance.packaged(exe) {
                        return Err(IDENTITY_ERROR.into());
                    }
                    if !instance.verified()? {
                        return Err("所选实例的回环端口未就绪，请稍后重试。".into());
                    }
                    instance
                }
            });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_only_rejects_external_listeners() {
        let port = 42000u16;
        let pid = 1234;
        let local = MIB_TCPROW_OWNER_PID {
            dwLocalAddr: u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets()),
            dwLocalPort: port.to_be().into(),
            dwOwningPid: pid,
            ..Default::default()
        };
        let wildcard = MIB_TCPROW_OWNER_PID {
            dwLocalAddr: 0,
            ..local
        };
        let wildcard6 = MIB_TCP6ROW_OWNER_PID {
            ucLocalAddr: Ipv6Addr::UNSPECIFIED.octets(),
            dwLocalPort: local.dwLocalPort,
            dwOwningPid: pid,
            ..Default::default()
        };
        assert!(owns_loopback_port(port, pid, &[local], &[]));
        let another = MIB_TCPROW_OWNER_PID {
            dwLocalPort: (port + 1).to_be().into(),
            ..local
        };
        let unrelated = MIB_TCPROW_OWNER_PID {
            dwOwningPid: pid + 1,
            ..another
        };
        assert_eq!(dynamic_port(pid, &[local, unrelated], &[]), Ok(port));
        assert!(dynamic_port(pid, &[local, another], &[]).is_err());
        assert!(dynamic_port(pid, &[unrelated], &[]).is_err());
        assert!(dynamic_port(pid, &[local, wildcard], &[]).is_err());
        assert!(dynamic_port(pid, &[local], &[wildcard6]).is_err());
        let conflict = MIB_TCPROW_OWNER_PID {
            dwOwningPid: pid + 1,
            ..local
        };
        assert!(dynamic_port(pid, &[local, conflict], &[]).is_err());
        assert!(!owns_loopback_port(port, pid, &[wildcard], &[]));
        // 即使已经找到回环监听，同进程同端口的对外监听也必须拒绝。
        assert!(!owns_loopback_port(port, pid, &[local, wildcard], &[]));
        assert!(!owns_loopback_port(port, pid, &[local], &[wildcard6]));
    }

    #[test]
    fn legacy_client_path() {
        let root = PathBuf::from(env::var_os("USERPROFILE").unwrap());
        assert_eq!(
            client_folder().unwrap(),
            root.join(r"AppData\Local\CodexThemeStudio")
        );
    }

    #[test]
    fn main_instance_requires_own_marker_and_loopback() {
        let folder = Path::new(r"C:\工作 室");
        let profile = folder.join("Profile");
        let line = format!(
            r#""C:\Program Files\ChatGPT.exe" --remote-debugging-address=127.0.0.1 --remote-debugging-port=42000 {MAIN_MARKER}"#
        );
        let identify = |s: &str| managed_port(s, Target::Main, &profile);
        assert_eq!(identify(&line).unwrap(), Some(Endpoint::Fixed(42000)));
        let dynamic = format!("ChatGPT.exe {}", crate::links::arguments(42000));
        assert_eq!(identify(&dynamic).unwrap(), Some(Endpoint::Dynamic(42000)));
        for bad in [
            "--codex-theme-install=7",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-pipe",
        ] {
            assert!(identify(&format!("{dynamic} {bad}")).is_err());
        }
        for bad in ["0", "65536", "-1", ""] {
            assert!(identify(&dynamic.replace("42000", bad)).is_err());
        }
        assert_eq!(
            managed_port(&line, Target::Independent, &profile).unwrap(),
            None
        );
        assert_eq!(identify("ChatGPT.exe").unwrap_err(), MAIN_BUSY);
        assert_eq!(identify(&format!("{line} --type=renderer")).unwrap(), None);
        assert_eq!(
            identify(&format!(r#"{line} "--user-data-dir=C:\工作 室\Profile""#)).unwrap(),
            None
        );
        for rejected in [
            line.replace(MAIN_MARKER, ""),
            format!("{line} {MAIN_MARKER}"),
            line.replace("127.0.0.1", "0.0.0.0"),
            line.replace("42000", "0"),
            format!("{line} --remote-debugging-port=42001"),
        ] {
            assert!(identify(&rejected).is_err());
        }
    }

    #[test]
    fn package_and_profile_filter() {
        let package =
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1215.5372.0_x64__2p2nqsd0c76g0";
        assert_eq!(package_version(package), Some([26, 1215, 5372, 0]));
        for invalid in [
            package.replace("WindowsApps", "Temp"),
            package.replace("OpenAI.Codex", "Other"),
            package.replace("x64", "tool"),
            package.replace("2p2nqsd0c76g0", "other"),
        ] {
            assert_eq!(package_version(&invalid), None);
        }
        let profile = Path::new(r"C:\工作 室\Profile");
        let line = r#""C:\Program Files\ChatGPT.exe" --remote-debugging-address=127.0.0.1 --remote-debugging-port=42000 "--user-data-dir=C:\工作 室\Profile""#;
        assert_eq!(
            managed_port(line, Target::Independent, profile).unwrap(),
            Some(Endpoint::Fixed(42000))
        );
        assert_eq!(managed_port(line, Target::Main, profile).unwrap(), None);
        for invalid in [
            line.replace("Profile", "Personal"),
            line.replace("127.0.0.1", "0.0.0.0"),
            line.replace("42000", "99999"),
            format!("{line} --type=renderer"),
            format!("{line} --remote-debugging-port=42001"),
        ] {
            assert_eq!(
                managed_port(&invalid, Target::Independent, profile).unwrap(),
                None
            );
        }
    }
}
