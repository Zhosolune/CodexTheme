//! 安装器和桌面程序共享管理窗口。界面只提交明确动作，文件和系统入口由安装事务处理。
mod reports;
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
    Maintenance,
    Help,
    About,
    Welcome,
    Confirm(Action),
    Removed,
}

impl Page {
    fn back(self) -> Self {
        match self {
            Self::Confirm(
                Action::Uninstall | Action::Repair | Action::Rollback | Action::Install(_),
            ) => Self::Maintenance,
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
    Topic(usize),
    Record(usize),
    Latest,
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
                String::new()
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
    older: Vec<String>,
    unsaved: bool,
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
        let version = value["version"]
            .as_str()
            .and_then(|v| release::version(v).map(|_| v))
            .map_or_else(|| "版本未知".into(), |v| format!("v{v}"));
        let text = format!(
            "服务 {version}\r\n{title}\r\n\r\n{}",
            lines.join("\r\n\r\n")
        );
        Self {
            title,
            text,
            error: errors > 0,
            ..Self::default()
        }
    }
}

// 不读取个人配置。首次安装时核对商店程序和官方启动别名。
fn preflight() -> Result<Report> {
    let app = windows::locate()?;
    release::compatible(&app.version)?;
    windows::checked_alias(&app.exe)?;
    let title = format!("Microsoft Store 版  {}", app.version);
    let text = format!("【正常】 ChatGPT {title}\r\n\r\n【正常】 官方启动别名可用。");
    Ok(Report {
        title,
        text,
        error: false,
        ..Report::default()
    })
}

#[derive(Default)]
struct Model {
    page: Page,
    root: PathBuf,
    payload: Option<&'static [u8]>,
    snapshot: Snapshot,
    report: Report,
    record: usize,
    topic: usize,
    latest: Option<Result<String>>,
    checking: Option<JoinHandle<Result<String>>>,
    message: String,
    error: bool,
    busy: Option<Event>,
}

impl Model {
    // 联网只由「检查更新」触发。查询不占用安装任务，允许随时返回和关闭。
    fn check_latest(&mut self) {
        if self.checking.is_none() {
            let current = self.snapshot.version.clone();
            self.checking = Some(thread::spawn(move || {
                release::check(current.as_deref().unwrap_or(release::CURRENT)).map(|r| r.latest)
            }));
        }
    }

    fn poll_latest(&mut self) -> bool {
        if self.checking.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.checking.take()
        {
            self.latest = Some(
                job.join()
                    .unwrap_or_else(|_| Err("查询中断，请重试。".into())),
            );
            if self.page == Page::About {
                self.snapshot = Snapshot::read(&self.root);
                return true;
            }
        }
        false
    }

    fn run(&mut self, event: Event) -> JoinHandle<Result<Report>> {
        let root = self.root.clone();
        let payload = self.payload;
        self.error = false;
        self.message.clear();
        self.busy = Some(event);
        thread::spawn(move || match event {
            Event::Check if installer::installed(&root) => Ok(Report::diagnose(&root)),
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
            self.record = 0;
            self.report = result.unwrap_or_else(|text| Report {
                title: "检查未通过".into(),
                text,
                error: true,
                ..Report::default()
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
        self.page = match action {
            Action::Install(Some(Mode::Full)) => Page::Welcome,
            Action::Uninstall => Page::Removed,
            _ => Page::Home,
        };
        // 开关和启停结果由控件本身表示，只有界面上看不出变化的操作才短暂提示。
        self.message = match action {
            Action::Install(Some(Mode::ServiceOnly)) => "已切换为仅服务模式",
            Action::Restart => "服务已重启",
            Action::Repair | Action::Update => "程序文件已更新",
            Action::Rollback => "已回退到上一版",
            _ => "",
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
            // 设置项已移到主页，兼容原设置入口。
            Some("--settings") => Page::Home,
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
