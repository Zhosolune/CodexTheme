//! 网络请求在独立线程执行，避免阻塞面板操作和样式保活。
use crate::Result;
use codex_theme::{
    maintenance,
    release::{self, Release},
};
use serde_json::{Value, json};
use std::{
    os::windows::io::{AsHandle, BorrowedHandle},
    path::Path,
    process::Child,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Controls {
    mode: Option<codex_theme::deployment::Mode>,
    pub safe: bool,
    pub host: String,
    source: Option<fn() -> Result<Release>>,
    pending: Option<JoinHandle<Result<Release>>>,
    latest: Option<Release>,
    next: Option<Instant>,
    message: String,
    worker: Option<Child>,
}

impl Controls {
    /// 版本检查和更新互斥，直接等待当前工作线程或子进程结束。
    pub(crate) fn task(&self) -> Option<BorrowedHandle<'_>> {
        self.pending
            .as_ref()
            .map(AsHandle::as_handle)
            .or_else(|| self.worker.as_ref().map(AsHandle::as_handle))
    }

    pub(crate) fn report(&mut self, message: String) {
        self.message = message;
    }
    // 测试服务始终使用隔离页面，不向发行仓库发送 HTTP 请求。
    pub fn new(dir: &Path) -> Self {
        Self {
            mode: dir
                .parent()
                .and_then(Path::parent)
                .and_then(|root| codex_theme::deployment::Mode::read(root).ok().flatten()),
            safe: dir.join("safe-mode").is_file(),
            source: if cfg!(test) || release::REPOSITORY.is_empty() {
                None
            } else {
                Some(|| release::check(release::CURRENT))
            },
            ..Self::default()
        }
    }

    fn check(&mut self) {
        let Some(source) = self.source else { return };
        if self.pending.is_some() || self.worker.is_some() {
            return;
        }
        self.latest = None;
        self.next = Some(Instant::now() + Duration::from_secs(86400));
        self.message = "正在检查更新…".into();
        self.pending = Some(thread::spawn(source));
    }

    // 关闭自动检查后不再调度新请求。仅用户点击才会下载、安装。
    pub fn tick(&mut self, dir: &Path) {
        if let Some(child) = self.worker.as_mut()
            && !matches!(child.try_wait(), Ok(None))
        {
            self.worker = None;
            self.message =
                maintenance::last(dir).unwrap_or_else(|| "更新进程已退出，请重新检查。".into());
        }
        if self.pending.as_ref().is_some_and(JoinHandle::is_finished) {
            let task = self.pending.take().unwrap();
            match task.join().unwrap_or_else(|_| Err("版本检查失败。".into())) {
                Ok(info) => {
                    info.remember(dir);
                    self.message = if !info.newer {
                        "已是最新版本。".into()
                    } else {
                        info.reason
                            .clone()
                            .unwrap_or_else(|| "有新版本可用。".into())
                    };
                    self.latest = Some(info);
                }
                Err(msg) => self.message = msg,
            }
        }
        if self.source.is_some()
            && dir.join("auto-check").is_file()
            && self.next.is_none_or(|v| Instant::now() >= v)
        {
            self.check()
        }
    }

    pub fn view(&self, dir: &Path) -> Value {
        json!({"current":release::CURRENT,"installMode":self.mode,"release":self.latest,"safe":self.safe,"host":self.host,
            "compatibility":release::compatibility(&self.host),"auto":dir.join("auto-check").is_file(),
            "configured":self.source.is_some(),"busy":self.pending.is_some()||self.worker.is_some(),
            "message":if self.message.is_empty(){maintenance::last(dir).unwrap_or_default()}else{self.message.clone()}})
    }

    pub fn request(&mut self, dir: &Path, op: &Value) {
        if let Err(msg) = self.handle(dir, op) {
            self.message = msg
        }
    }

    fn handle(&mut self, dir: &Path, op: &Value) -> Result<()> {
        match op["maintenance"].as_str() {
            Some("check") => self.check(),
            Some(key @ ("auto-check" | "safe-mode")) => {
                maintenance::set(dir, key, op["on"].as_bool().ok_or("开关参数无效。")?)?;
            }
            Some("update") if self.worker.is_none() && self.pending.is_none() => {
                let release = self.latest.as_ref().ok_or("请先检查更新。")?;
                if op["version"] != release.latest {
                    return Err("版本已变化，请重新检查。".into());
                }
                let root = dir
                    .parent()
                    .and_then(Path::parent)
                    .ok_or("找不到安装目录。")?;
                self.worker = Some(maintenance::spawn(root, release)?);
                self.message = "正在下载并校验更新，完成后将重新连接主题服务…".into();
            }
            _ => return Err("无效或重复的维护请求。".into()),
        }
        Ok(())
    }
}

#[test]
fn manual_and_periodic_checks_respect_opt_out() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("enabled"), "44000").unwrap();
    let mut controls = Controls {
        source: Some(|| Err("模拟离线".into())),
        ..Controls::default()
    };
    controls.tick(dir);
    assert!(controls.pending.is_none());
    std::fs::write(dir.join("auto-check"), "1").unwrap();
    controls.tick(dir);
    assert!(controls.pending.is_some());
    let start = Instant::now();
    crate::wake::wait(&[controls.task().unwrap()], Duration::from_secs(3)).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    controls.tick(dir);
    assert!(controls.task().is_none());
    assert_eq!(controls.message, "模拟离线");
    assert!(controls.next.unwrap() > Instant::now() + Duration::from_secs(86000));
    controls.request(dir, &json!({"maintenance":"auto-check","on":false}));
    controls.next = None;
    controls.tick(dir);
    assert!(controls.pending.is_none());
    controls.request(dir, &json!({"maintenance":"check"}));
    assert!(controls.pending.take().unwrap().join().unwrap().is_err());
    controls.request(dir, &json!({"maintenance":"update","version":"9.9.9"}));
    assert!(controls.worker.is_none());
}

#[test]
fn child_exit_notifies_without_update_or_network() {
    use std::os::windows::process::CommandExt;
    let dir = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut controls = Controls {
        worker: Some(child),
        ..Controls::default()
    };
    let start = Instant::now();
    crate::wake::wait(&[controls.task().unwrap()], Duration::from_secs(4)).unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    controls.tick(dir.path());
    assert!(controls.task().is_none());
    assert!(controls.message.contains("已退出"));
}
