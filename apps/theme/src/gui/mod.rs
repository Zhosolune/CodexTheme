//! 安装器和桌面程序共享管理窗口。界面只提交明确动作，文件和系统入口由安装事务处理。
mod view;
mod win32;

use crate::{
    Result,
    deployment::{self, Mode},
    installer::{self, Action},
    registration, release, windows,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Diagnostics,
    Settings,
    Help,
    About,
    Welcome,
    Confirm(Action),
    Removed,
}

impl Page {
    fn back(self) -> Self {
        match self {
            Self::Confirm(Action::Link(false)) => Self::Settings,
            _ => Self::Home,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Go(Page),
    Run(Action),
    Check,
    Copy,
    Close,
}

#[derive(Default, PartialEq, Eq)]
struct Snapshot {
    present: bool,
    mode: Option<Mode>,
    version: Option<String>,
    running: bool,
    status: String,
    login: bool,
    linked: bool,
    safe: bool,
    backup: bool,
}

impl Snapshot {
    // 首页刷新只读取服务本地状态。窗口样式的实际验证仅由用户显式触发。
    fn read(root: &Path) -> Self {
        if !installer::installed(root) {
            return Self::default();
        }
        let folder = root.join(".local");
        let dir = folder.join("resident");
        let running = registration::service_running(&dir);
        Self {
            present: true,
            mode: Mode::read(root).ok().flatten(),
            version: deployment::installed_version(root),
            running,
            status: if running {
                fs::read_to_string(dir.join("status"))
                    .unwrap_or_else(|_| "正在连接 ChatGPT…".into())
            } else {
                "启动服务后，从原版图标打开 ChatGPT。".into()
            },
            login: registration::login_matches(&root.join(crate::links::SERVICE)).unwrap_or(false),
            linked: fs::read(dir.join("start-menu")).is_ok_and(|v| v == b"1"),
            safe: dir.join("safe-mode").is_file(),
            backup: folder.join(deployment::BACKUP).is_file(),
        }
    }
}

#[derive(Default)]
struct Report {
    title: String,
    text: String,
    error: bool,
}

impl Report {
    fn from_checks(value: &Value) -> Self {
        let mut lines = Vec::new();
        let mut errors = 0;
        let mut waiting = false;
        for entry in value["checks"].as_array().into_iter().flatten() {
            let detail = entry["detail"].as_str().unwrap_or_default();
            let label = match entry["status"].as_str() {
                Some("ok") => "正常",
                _ if entry["id"] == "connection" && detail.starts_with("客户端尚未运行") => {
                    waiting = true;
                    "等待"
                }
                Some("warn") => "提示",
                _ => {
                    errors += 1;
                    "异常"
                }
            };
            lines.push(format!("【{label}】 {detail}"));
        }
        let title = if errors > 0 {
            format!("发现 {errors} 项异常，请查看报告")
        } else if waiting {
            "等待打开 ChatGPT".into()
        } else {
            match value["mode"].as_str() {
                Some("theme") => "面板与主题样式已生效",
                Some("native") => "面板正常，当前使用官方外观",
                _ => "检查完成",
            }
            .into()
        };
        let text = format!(
            "Codex Theme v{}   ·   {title}\r\n\r\n{}",
            value["version"].as_str().unwrap_or(release::CURRENT),
            lines.join("\r\n\r\n")
        );
        Self {
            title,
            text,
            error: errors > 0,
        }
    }
}

// 不读取个人配置。首次安装时核对商店程序和官方启动别名。
fn preflight() -> Result<Report> {
    let app = windows::locate()?;
    release::compatible(&app.version)?;
    windows::checked_alias(&app.exe)?;
    let title = format!("已找到 Microsoft Store 版 ChatGPT  {}", app.version);
    let text = format!(
        "【正常】 {title}\r\n\r\n【正常】 官方启动别名可用。\r\n\r\n安装后可在此检查登录项、主题服务和客户端连接。"
    );
    Ok(Report {
        title,
        text,
        error: false,
    })
}

#[derive(Default)]
struct Model {
    page: Page,
    root: PathBuf,
    payload: Option<&'static [u8]>,
    snapshot: Snapshot,
    report: Report,
    message: String,
    error: bool,
    busy: Option<Event>,
}

impl Model {
    fn run(&mut self, event: Event) -> JoinHandle<Result<Report>> {
        let root = self.root.clone();
        let payload = self.payload;
        self.error = false;
        self.message.clear();
        self.busy = Some(event);
        thread::spawn(move || match event {
            Event::Check if installer::installed(&root) => {
                installer::diagnose(&root, true).map(|v| Report::from_checks(&v))
            }
            Event::Check => preflight(),
            Event::Run(action) => {
                installer::execute(&root, action, payload)?;
                Ok(Report::default())
            }
            _ => Err("未知操作。".into()),
        })
    }

    fn finish(&mut self, result: Result<Report>) {
        let event = self.busy.take();
        self.snapshot = Snapshot::read(&self.root);
        if event == Some(Event::Check) {
            self.report = result.unwrap_or_else(|text| Report {
                title: "检查未通过".into(),
                text,
                error: true,
            });
            return;
        }
        if let Err(reason) = result {
            self.error = true;
            self.message = reason;
            if matches!(self.page, Page::Confirm(_)) {
                self.page = self.page.back();
            }
            return;
        }
        self.report = Report::default();
        let Some(Event::Run(action)) = event else {
            return;
        };
        self.message = match action {
            Action::Install(Some(Mode::Full)) => {
                self.page = Page::Welcome;
                ""
            }
            Action::Uninstall => {
                self.page = Page::Removed;
                ""
            }
            Action::Install(_) => {
                self.page = Page::Home;
                "已切换为仅服务模式。"
            }
            Action::Repair | Action::Update => {
                self.page = Page::Home;
                "已修复安装并启动服务。"
            }
            Action::Rollback => {
                self.page = Page::Home;
                "已回退到上一版，个人设置已保留。"
            }
            Action::Stop => {
                self.page = Page::Home;
                "服务已停止，下次登录仍遵循登录启动设置。"
            }
            Action::Start => "主题服务已启动。",
            Action::Restart => "已重新启动主题服务。",
            Action::Login(_) | Action::Safe(_) | Action::Link(_) => {
                self.page = Page::Settings;
                "设置已保存。"
            }
        }
        .into();
    }
}

/// 打开管理窗口。仅无参数安装包拥有完整嵌入资源，已安装的管理器使用本地修复材料。
pub fn open(root: Result<PathBuf>, payload: Option<&'static [u8]>, entry: Option<&str>) {
    let result = root.and_then(|root| {
        if payload.is_some_and(<[u8]>::is_empty) {
            return Err("缺少交付资源，请使用 package.ps1 生成的安装程序。".into());
        }
        let snapshot = Snapshot::read(&root);
        if payload.is_none() && snapshot.mode != Some(Mode::Full) {
            return Err("未找到完整安装记录，请重新运行安装包。".into());
        }
        let page = match entry {
            Some("--uninstall") => Page::Confirm(Action::Uninstall),
            Some("--diagnose") => Page::Diagnostics,
            Some("--settings") => Page::Settings,
            _ => Page::Home,
        };
        win32::run(Model {
            root,
            payload,
            page,
            snapshot,
            ..Model::default()
        })
    });
    if let Err(message) = result {
        win32::error(&message);
    }
}

#[test]
fn waiting_and_native_are_not_failed_installs() {
    use serde_json::json;
    let waiting = Report::from_checks(
        &json!({"ok":false,"checks":[{"id":"connection","status":"error","detail":"客户端尚未运行，请重试"}]}),
    );
    assert!(!waiting.error && waiting.title.contains("等待"));
    let native = Report::from_checks(&json!({"mode":"native","checks":[]}));
    assert!(!native.error && native.title.contains("官方外观"));
    let failure =
        Report::from_checks(&json!({"checks":[{"status":"error","id":"service","detail":"异常"}]}));
    assert!(failure.error);
}
