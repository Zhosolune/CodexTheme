//! 按需执行的只读诊断。报告不包含端口、窗口内容、个人路径或主题名。
use crate::{Result, cdp, links, service, target::Target, windows};
use codex_theme::registration;
use serde::Serialize;
use std::{ffi::OsString, fs, path::Path, thread};
use uuid::Uuid;

#[derive(Serialize)]
struct Check {
    id: &'static str,
    status: &'static str,
    detail: String,
}

#[derive(Serialize)]
struct Report {
    command: &'static str,
    version: &'static str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    windows: Option<usize>,
    checks: Vec<Check>,
}

impl Report {
    fn new(verify: bool) -> Self {
        Self {
            command: if verify { "verify" } else { "doctor" },
            version: env!("CARGO_PKG_VERSION"),
            ok: true,
            mode: None,
            windows: None,
            checks: Vec::new(),
        }
    }

    // 警告仅提示非受管入口等可选项，不使正常安装返回失败。
    fn push(&mut self, id: &'static str, status: &'static str, detail: impl Into<String>) {
        self.ok &= status != "error";
        self.checks.push(Check {
            id,
            status,
            detail: detail.into(),
        });
    }

    fn check(&mut self, id: &'static str, valid: bool, pass: &str, fail: &str) {
        self.push(
            id,
            if valid { "ok" } else { "error" },
            if valid { pass } else { fail },
        );
    }

    fn render(&self, json: bool) -> String {
        if json {
            return serde_json::to_string(self).expect("诊断字段均为可序列化数据");
        }
        let mut out = format!("Codex Theme {} · {}\n", self.version, self.command);
        for item in &self.checks {
            let label = match item.status {
                "ok" => "正常",
                "warn" => "提示",
                _ => "异常",
            };
            out.push_str(&format!("[{label}] {}\n", item.detail));
        }
        out
    }
}

// 仅发送固定查询，绝不调用面板刷新或重新注入。校验本轮服务、挂载和实际生效的 CSS。
pub(crate) fn probe(
    client: &windows::Instance,
    dir: &Path,
    port: u16,
) -> Result<(usize, &'static str)> {
    if port == 0 || client.port != port {
        return Err("端口与当前安装不一致，请从已配置的启动入口重新打开客户端。".into());
    }
    let owner = fs::read_to_string(dir.join("owner"))
        .ok()
        .and_then(|s| Uuid::parse_str(&s).ok())
        .ok_or("缺少本轮服务标记，请修复常驻服务。")?;
    let ids = service::pages(client)?;
    if ids.is_empty() {
        return Err("未找到可验证的应用窗口，请打开主窗口后重试。".into());
    }
    let query = format!(
        r#"(()=>{{
        const s=window[Symbol.for('local.codex.theme.studio.sheet')];
        if(!s || s.owner!=='{owner}' || !s.panel || s.disabled ||
           !document.adoptedStyleSheets.includes(s) || !s.cssRules.length) return null;
        const style=getComputedStyle(document.documentElement);
        const mode=style.getPropertyValue('--codex-theme-mode').trim();
        if(mode==='theme' && !style.getPropertyValue('--studio-accent').trim()) return null;
        return mode;
    }})()"#
    );
    let results = cdp::send(client, &ids, query, false)?;
    let mut mode = None;
    for value in results {
        let current =
            match value?.as_str() {
                Some("theme") => "theme",
                Some("native") => "native",
                _ => return Err(
                    "至少一个窗口缺少本轮面板或生效样式，请等待页面加载后重试，仍失败请修复安装。"
                        .into(),
                ),
            };
        if mode.is_some_and(|m| m != current) {
            return Err("多个窗口的外观尚未同步，请稍后重试。".into());
        }
        mode = Some(current);
    }
    Ok((ids.len(), mode.ok_or("没有可验证的窗口。")?))
}

// 使用安装记录交叉核对启用标记，绝不通过诊断参数接受外部端口。
fn configured_port(dir: &Path) -> Option<u16> {
    let port = fs::read_to_string(dir.join("port"))
        .ok()?
        .parse::<u16>()
        .ok()?;
    (port != 0 && fs::read_to_string(dir.join("enabled")).ok()? == port.to_string()).then_some(port)
}

fn diagnose(root: &Path, verify: bool) -> Report {
    let mut report = Report::new(verify);
    let dir = root.join(".local/resident");
    let port = configured_port(&dir);
    let running = registration::service_running(&dir);
    report.check(
        "enabled",
        port.is_some(),
        "安装与启用记录一致",
        "启用记录缺失或不一致，请运行安装器安装或修复。",
    );
    report.check(
        "service",
        running,
        "常驻服务正在运行",
        "常驻服务未运行，请运行安装器修复。",
    );
    let missing = ["sarasa", "slab", "inter", "google", "googleCode"]
        .into_iter()
        .filter(|id| theme_core::font_data(root, id).is_none())
        .collect::<Vec<_>>();
    report.check(
        "fonts",
        missing.is_empty(),
        "随包字体校验通过",
        &format!("随包字体缺失或损坏（{}），请重新安装。", missing.join("、")),
    );
    let app = match windows::locate() {
        Ok(app) => app,
        Err(reason) => {
            report.push("client", "error", reason);
            return report;
        }
    };
    report.push("client", "ok", format!("商店客户端 {}", app.version));
    let Some(port) = port else {
        return report;
    };
    // Shell 使用独立的 STA 线程，避免占用主线程上 WMI 的 COM 单元。
    let entries = thread::scope(|scope| {
        scope
            .spawn(|| -> Result<_> {
                let _com = links::Apartment::start()?;
                let places = links::Locations::current()?;
                let (count, login) =
                    links::check(&dir, &places, &app.exe, &root.join(links::SERVICE), port);
                Ok((count, login, links::pinned_warning(&app.exe, port)))
            })
            .join()
    });
    match entries {
        Ok(Ok((count, login, pinned))) => {
            report.check(
                "startup",
                login,
                "登录启动项指向本安装目录",
                "登录启动项缺失或指向其他程序，请检查后修复。",
            );
            report.check(
                "shortcuts",
                count > 0,
                &format!("可用的受管入口共 {count} 个"),
                "没有可用的受管入口，请运行安装器修复。",
            );
            if pinned {
                report.push(
                    "taskbar",
                    "warn",
                    "任务栏入口可能沿用旧参数，请从受管入口启动并重新固定。",
                );
            }
        }
        _ => report.push("shortcuts", "error", "无法检查当前用户的启动入口。"),
    }
    match windows::existing(&app.exe, Target::Main) {
        Ok(Some(client)) if client.port == port => {
            report.push("connection", "ok", "已确认客户端进程及本机调试端口归属");
            if verify && running {
                match probe(&client, &dir, port) {
                    Ok((count, mode)) => {
                        report.mode = Some(mode);
                        report.windows = Some(count);
                        report.push(
                            "injection",
                            "ok",
                            format!(
                                "{count} 个窗口已验证，{}",
                                if mode == "theme" {
                                    "主题已生效"
                                } else {
                                    "面板正常，当前使用官方基础主题"
                                }
                            ),
                        )
                    }
                    Err(reason) => report.push("injection", "error", reason),
                }
            }
        }
        Ok(Some(_)) => report.push(
            "connection",
            "error",
            "启动端口不一致，请完全退出后从已配置的入口打开。",
        ),
        Ok(None) => report.push(
            "connection",
            if verify { "error" } else { "warn" },
            "客户端尚未运行，请从已配置的入口启动后执行 verify。",
        ),
        Err(reason) => report.push("connection", "error", reason),
    }
    report
}

/// 仅显式命令尝试附加父控制台，保持后台启动静默，支持 PowerShell 管道。
pub(crate) fn command(root: &Path, args: &[OsString]) -> i32 {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: 不创建窗口，也不替换调用方为管道或重定向提供的有效句柄。
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let valid = matches!(args.len(), 1 | 2) && (args.len() == 1 || args[1] == "--json");
    if !valid || !(args[0] == "doctor" || args[0] == "verify") {
        println!("用法  CodexThemeService.exe doctor|verify [--json]");
        return 2;
    }
    let report = diagnose(root, args[0] == "verify");
    println!("{}", report.render(args.len() == 2));
    i32::from(!report.ok)
}

#[test]
fn inconsistent_installation_and_json_exit_state() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    assert_eq!(configured_port(dir), None);
    fs::write(dir.join("port"), "43000").unwrap();
    fs::write(dir.join("enabled"), "43001").unwrap();
    assert_eq!(configured_port(dir), None);
    fs::write(dir.join("enabled"), "43000").unwrap();
    assert_eq!(configured_port(dir), Some(43000));
    let mut report = Report::new(true);
    report.push("taskbar", "warn", "旧入口");
    assert!(report.ok);
    report.push("connection", "error", "未启动");
    let value: serde_json::Value = serde_json::from_str(&report.render(true)).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["command"], "verify");
    assert!(report.render(false).contains("[异常] 未启动"));
}
