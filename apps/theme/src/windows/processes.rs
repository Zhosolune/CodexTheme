//! 共享进程快照。只查询同会话候选程序，避免在冷启动时等待 WMI 提供程序。
use super::{QUERY, official_path};
use crate::Result;
use std::{
    collections::HashMap,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    process,
};
use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
    Win32::{
        Foundation::{
            ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE, UNICODE_STRING,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    },
};

pub(super) struct Client {
    pub process_id: u32,
    pub parent_process_id: u32,
    pub session_id: u32,
    pub executable_path: Option<String>,
    pub command_line: Option<String>,
}

pub(super) struct Snapshot {
    pub parents: HashMap<u32, u32>,
    pub clients: Vec<Client>,
}

pub(super) fn open(pid: u32, rights: u32) -> Option<OwnedHandle> {
    // SAFETY: 成功返回的句柄由 OwnedHandle 独占关闭。
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, 0, pid) };
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

pub(super) fn image(handle: HANDLE) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: 仅查询进程映像路径，缓冲区按 UTF-16 字符计数。
    (unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) } != 0)
        .then(|| PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
}

// 原生接口返回指向本地输出缓冲区的 UTF-16 字符串。拒绝越界、截断或畸形结果。
fn decode(buffer: &[usize], written: usize) -> Option<String> {
    if written < size_of::<UNICODE_STRING>() || written > size_of_val(buffer) {
        return None;
    }
    // SAFETY: usize 数组满足结构体对齐要求，已核对头部长度。
    let header = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let bytes = usize::from(header.Length);
    let start = (header.Buffer as usize).checked_sub(buffer.as_ptr() as usize)?;
    if bytes == 0
        || !bytes.is_multiple_of(2)
        || !start.is_multiple_of(2)
        || start < size_of::<UNICODE_STRING>()
        || start.checked_add(bytes)? > written
    {
        return None;
    }
    // SAFETY: 用本地数组重建指针，范围和对齐经上方检查。
    let text = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(start / 2), bytes / 2)
    };
    (!text.contains(&0))
        .then(|| String::from_utf16(text).ok())
        .flatten()
}

// 仅对已核实为商店客户端的句柄读取启动参数，不保留或记录参数原文。
pub(super) fn command_line(handle: HANDLE) -> Option<String> {
    let mut buffer = vec![0usize; (65536 + size_of::<UNICODE_STRING>()) / size_of::<usize>()];
    let mut written = 0;
    // SAFETY: 查询仅需有限查询权限，系统将头部和字符串复制到调用方持有的缓冲区。
    let result = unsafe {
        NtQueryInformationProcess(
            handle,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size_of_val(buffer.as_slice()) as u32,
            &mut written,
        )
    };
    if result != 0 {
        return None;
    }
    decode(&buffer, written as usize)
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    // SAFETY: 输出参数由本函数提供。
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

// shell 仅在启动联动检查时提供。其余调用只需应用进程及父子关系。
pub(super) fn capture(shell: Option<u32>) -> Result<Snapshot> {
    let current = session(process::id()).ok_or(QUERY)?;
    // SAFETY: 只枚举进程，成功后由 OwnedHandle 统一释放快照。
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(QUERY.into());
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut parents = HashMap::new();
    let mut clients = Vec::new();
    // SAFETY: 每次迭代复用已初始化尺寸的结构体，句柄在整轮枚举期间存活。
    let mut more = unsafe { Process32FirstW(handle.as_raw_handle(), &mut entry) };
    while more != 0 {
        let pid = entry.th32ProcessID;
        parents.insert(pid, entry.th32ParentProcessID);
        let name = &entry.szExeFile[..entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len())];
        let named = |s: &str| {
            name.len() == s.len()
                && name
                    .iter()
                    .zip(s.bytes())
                    .all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(&b))
        };
        let app = named("ChatGPT.exe") || named("Codex.exe");
        if (app
            || shell.is_some_and(|id| {
                id == pid || named("StartMenuExperienceHost.exe") || named("SearchHost.exe")
            }))
            && session(pid) == Some(current)
        {
            let h = open(pid, 0);
            let path = h.as_ref().and_then(|h| image(h.as_raw_handle()));
            let line = h
                .as_ref()
                .filter(|_| app && path.as_deref().is_some_and(official_path))
                .and_then(|h| command_line(h.as_raw_handle()));
            // 无法查证的菜单或搜索宿主不能作为可信来源，也不应阻止其他入口。
            // 客户端候选始终保留，无法核验其他实例时仍须跳过接管。
            if app || shell == Some(pid) || path.is_some() {
                clients.push(Client {
                    process_id: pid,
                    parent_process_id: entry.th32ParentProcessID,
                    session_id: current,
                    executable_path: path.map(|p| p.to_string_lossy().into_owned()),
                    command_line: line,
                });
            }
        }
        more = unsafe { Process32NextW(handle.as_raw_handle(), &mut entry) };
    }
    if unsafe { GetLastError() } != ERROR_NO_MORE_FILES || !parents.contains_key(&process::id()) {
        return Err(QUERY.into());
    }
    Ok(Snapshot { parents, clients })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_and_parent_of_test_binary() {
        let h = open(process::id(), 0).unwrap();
        let line = command_line(h.as_raw_handle()).unwrap();
        assert!(
            line.contains(
                std::env::current_exe()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
            )
        );
        let tree = capture(None).unwrap();
        assert_ne!(tree.parents[&process::id()], 0);
    }

    #[test]
    fn malformed_native_response_is_rejected() {
        let mut buf = [0usize; 8];
        let total = size_of_val(&buf);
        assert!(decode(&buf, 0).is_none());
        assert!(decode(&buf, total + 1).is_none());
        assert!(decode(&buf, total).is_none());
        // SAFETY: 缓冲区足以容纳对齐的头部，模拟返回越界指针。
        unsafe {
            let header = buf.as_mut_ptr().cast::<UNICODE_STRING>();
            (*header).Buffer = buf.as_mut_ptr().add(7).cast();
            (*header).Length = 32;
        }
        assert!(decode(&buf, total).is_none());
    }
}
