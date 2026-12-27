//! 按需执行的只读诊断。报告不包含端口、窗口内容、个人路径或主题名。
use crate::{Result, cdp, links, service, target::Target, windows};
use codex_theme::{maintenance, registration, release};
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
#[serde(rename_all = "camelCase")]
struct Report {
    command: &'static str,
    version: &'static str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    windows: Option<usize>,
    host_version: Option<String>,
    compatibility: Option<&'static str>,
    safe_mode: bool,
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
            safe_mode: false,
            host_version: None,
            compatibility: None,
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
    installation: u16,
) -> Result<(usize, &'static str)> {
    if !client.belongs_to(installation) {
        return Err("启动标识与当前安装不一致，请从已配置的启动入口重新打开客户端。".into());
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
fn installation_id(dir: &Path) -> Option<u16> {
    let installation = fs::read_to_string(dir.join("port"))
        .ok()?
        .parse::<u16>()
        .ok()?;
    (installation != 0 && fs::read_to_string(dir.join("enabled")).ok()? == installation.to_string())
        .then_some(installation)
}

// 普通主窗口也先核验身份，再判断是否有联动参数。端口未就绪时不推断更新器状态。
fn report_identity(report: &mut Report, connection: &Result<Option<windows::Instance>>) {
    match connection {
        Err(e) if e == windows::IDENTITY_ERROR => report.push("packageIdentity", "error", e),
        Ok(None) => report.push(
            "packageIdentity",
            "warn",
            "等待 ChatGPT 主窗口启动后核验包身份。",
        ),
        Ok(Some(_)) => report.push(
            "packageIdentity",
            "ok",
            "已核对商店包全名、主应用标识及程序路径",
        ),
        Err(e) if e == windows::MAIN_BUSY => {
            report.push("packageIdentity", "ok", "普通主窗口的商店包身份正常")
        }
        Err(_) => report.push(
            "packageIdentity",
            "warn",
            "本轮未完成客户端连接检查，请稍后重试。",
        ),
    }
}

#[test]
fn identity_errors_fail_both_diagnostics() {
    for verify in [false, true] {
        let mut report = Report::new(verify);
        report_identity(&mut report, &Ok(None));
        assert!(report.ok);
        report_identity(&mut report, &Err(windows::IDENTITY_ERROR.into()));
        assert!(!report.ok);
        let item = report.checks.last().unwrap();
        assert_eq!((item.id, item.status), ("packageIdentity", "error"));
    }
}

fn diagnose(root: &Path, verify: bool) -> Report {
    let mut report = Report::new(verify);
    let dir = root.join(".local/resident");
    report.safe_mode = dir.join("safe-mode").is_file();
    if report.safe_mode {
        report.push(
            "safeMode",
            "warn",
            "安全模式已启用，个人主题与样式暂停使用。",
        )
    }
    let installation = installation_id(&dir);
    let running = registration::service_running(&dir);
    report.check(
        "enabled",
        installation.is_some(),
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
    report.host_version = Some(app.version.clone());
    report.compatibility = Some(release::compatibility(&app.version));
    if let Err(reason) = release::compatible(&app.version) {
        report.push("client", "error", reason);
        return report;
    }
    if report.compatibility == Some("unknown") {
        report.push(
            "client",
            "warn",
            format!(
                "商店客户端 {} 尚未验证，异常时请启用安全模式。",
                app.version
            ),
        );
    } else {
        report.push(
            "client",
            "ok",
            format!("商店客户端 {} 有适配样本。", app.version),
        );
    }
    match windows::checked_alias(&app.exe) {
        Ok(_) => report.push("executionAlias", "ok", "官方应用执行别名与商店主程序一致"),
        Err(reason) => report.push("executionAlias", "error", reason),
    }
    let Some(installation) = installation else {
        return report;
    };
    // Shell 使用独立的 STA 线程。
    let entries = thread::scope(|scope| {
        scope
            .spawn(|| -> Result<_> {
                let _com = links::Apartment::start()?;
                let places = links::Locations::current()?;
                let (count, login, legacy) =
                    links::check(&dir, &places, &root.join(links::SERVICE), installation);
                Ok((count, login, legacy, links::pinned_warning(installation)))
            })
            .join()
    });
    match entries {
        Ok(Ok((count, login, legacy, pinned))) => {
            if legacy {
                report.push(
                    "legacyShortcut",
                    "error",
                    "发现旧版固定端口或直接启动 EXE 的入口，请运行安装器修复并重新固定入口。",
                );
            }
            report.check(
                "startup",
                login,
                "登录启动项指向本安装目录",
                "登录启动项缺失或指向其他程序，请检查后修复。",
            );
            let menu = dir.join("start-menu").is_file();
            report.push(
                "startMenu",
                "ok",
                if menu {
                    "已启用原版图标冷启动联动"
                } else {
                    "原版图标冷启动联动已关闭"
                },
            );
            if count == 0 && !menu {
                report.push(
                    "shortcuts",
                    "warn",
                    "没有受管快捷方式，请开启原版图标冷启动联动或配置已有快捷方式。",
                );
            } else {
                report.push("shortcuts", "ok", format!("已有受管快捷方式共 {count} 个"));
            }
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
    if let Some(last) = windows::last_launch(&dir) {
        report.push("lastLaunch", "ok", format!("上次冷启动记录 · {last}"));
    }
    let started = std::time::Instant::now();
    let connection = windows::existing(&app.exe, Target::Main);
    report_identity(&mut report, &connection);
    report.push(
        "processCheck",
        "ok",
        format!("本次进程检查耗时 {} ms", started.elapsed().as_millis()),
    );
    match connection {
        Ok(Some(client)) if client.belongs_to(installation) => {
            if client.is_dynamic() {
                report.push(
                    "connection",
                    "ok",
                    "已核验安装标识和当前主进程的动态回环端口",
                );
            } else {
                report.push(
                    "connection",
                    "warn",
                    "当前窗口仍使用已核验的旧版固定端口，完全退出重开后切换动态端口。",
                );
            }
            if verify && running {
                match probe(&client, &dir, installation) {
                    Ok((count, mode)) => {
                        if report.safe_mode && mode != "native" {
                            report.push("safeMode", "error", "窗口尚未进入安全模式，请稍后重试。");
                            return report;
                        }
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
            "启动标识不一致，请完全退出后从已配置的入口打开。",
        ),
        Ok(None) => report.push(
            "connection",
            if verify { "error" } else { "warn" },
            "客户端尚未运行，请从已配置的入口启动后执行 verify。",
        ),
        Err(reason) if reason == windows::IDENTITY_ERROR => {
            report.push("connection", "error", "身份检查未通过，已跳过窗口连接。")
        }
        Err(reason) => report.push("connection", "error", reason),
    }
    report
}

/// 仅显式命令尝试附加父控制台，保持后台启动静默，支持 PowerShell 管道。
pub(crate) fn command(root: &Path, args: &[OsString]) -> i32 {
    maintenance::console();
    let json = args.last().is_some_and(|v| v == "--json");
    let args = &args[..args.len() - usize::from(json)];
    let command = args.first().and_then(|v| v.to_str()).unwrap_or("");
    let usage = "用法  CodexThemeService doctor|verify|status|check-update|safe-mode on/off|auto-check on/off|start-menu on/off [--json]";
    let result = match (command, args.len()) {
        ("doctor" | "verify", 1) => {
            let report = diagnose(root, command == "verify");
            println!("{}", report.render(json));
            return i32::from(!report.ok);
        }
        ("status", 1) => Ok(maintenance::status(root)),
        ("check-update", 1) => {
            release::check(release::CURRENT).map(|info| serde_json::json!({"release":info}))
        }
        ("auto-check" | "safe-mode" | "start-menu", 2) if args[1] == "on" || args[1] == "off" => {
            maintenance::set(&root.join(".local/resident"), command, args[1] == "on")
                .map(|_| maintenance::status(root))
        }
        _ => return maintenance::report("usage", Err(usage.into()), json),
    };
    maintenance::report(command, result, json)
}

#[test]
fn inconsistent_installation_and_json_exit_state() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    assert_eq!(installation_id(dir), None);
    fs::write(dir.join("port"), "43000").unwrap();
    fs::write(dir.join("enabled"), "43001").unwrap();
    assert_eq!(installation_id(dir), None);
    fs::write(dir.join("enabled"), "43000").unwrap();
    assert_eq!(installation_id(dir), Some(43000));
    let mut report = Report::new(true);
    report.push("taskbar", "warn", "旧入口");
    assert!(report.ok);
    report.push("connection", "error", "未启动");
    let value: serde_json::Value = serde_json::from_str(&report.render(true)).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["command"], "verify");
    assert!(report.render(false).contains("[异常] 未启动"));
}
