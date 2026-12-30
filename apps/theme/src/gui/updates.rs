//! 首页先比较本机服务、安装包和正式发行版。点击确认时仍使用进入确认页的目标。
use super::{Action, Model, Page, Result, Snapshot, deployment, installer, release};
use crate::maintenance;
use std::{
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Offer {
    Embedded,
    Online { version: String, identity: String },
}

impl Offer {
    pub fn version(&self) -> &str {
        match self {
            Self::Embedded => release::CURRENT,
            Self::Online { version, .. } => version,
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Embedded => "使用当前安装包更新至",
            Self::Online { .. } => "从 GitHub 下载并更新至",
        }
    }

    pub fn apply(&self, root: &Path, payload: Option<&[u8]>) -> Result<()> {
        match self {
            Self::Embedded => {
                let bytes = payload.ok_or("请重新打开安装包。")?;
                installer::execute(root, Action::Repair, Some(bytes))?;
            }
            Self::Online { identity, .. } => {
                let _guard = deployment::lock(root)?;
                maintenance::update(root, Some(identity))?;
            }
        }
        Ok(())
    }
}

impl Model {
    pub(super) fn notice(&self) -> Option<&release::Notice> {
        let local = self.latest.as_ref().and_then(|r| r.as_ref().ok());
        self.snapshot
            .cached
            .iter()
            .chain(local)
            .max_by_key(|n| n.checked)
    }

    pub(super) fn offer(&self) -> Option<Offer> {
        let installed = self
            .snapshot
            .version
            .as_deref()
            .and_then(release::version)?;
        let package = release::version(release::CURRENT)?;
        let offline = self.payload.is_some() && package > installed;
        if let Some(n) = self.notice()
            && let Some(v) = release::version(&n.version)
            && v > installed
            && (!offline || v > package)
            && self.snapshot.mode.is_some()
            && let Some(id) = &n.identity
        {
            return Some(Offer::Online {
                version: n.version.clone(),
                identity: id.clone(),
            });
        }
        offline.then_some(Offer::Embedded)
    }

    pub(super) fn automatic_due(&self) -> bool {
        self.page == Page::Home
            && self.snapshot.present
            && self.snapshot.auto
            && !self.error
            && self.busy.is_none()
            && self.checking.is_none()
            && !release::REPOSITORY.is_empty()
            && self.next_check.is_none_or(|t| Instant::now() >= t)
            && self.notice().is_none_or(|n| !n.fresh())
    }

    pub(super) fn check_latest(&mut self) {
        if self.checking.is_some() {
            return;
        }
        let current = self.snapshot.version.clone();
        let dir = self.root.join(".local/resident");
        self.next_check = Some(Instant::now() + Duration::from_secs(86400));
        self.checking = Some(thread::spawn(move || {
            let info = release::check(current.as_deref().unwrap_or(release::CURRENT))?;
            info.remember(&dir);
            Ok(info.notice())
        }));
    }

    pub(super) fn poll_latest(&mut self) -> bool {
        if self.checking.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.checking.take()
        {
            self.latest = Some(
                job.join()
                    .unwrap_or_else(|_| Err("查询中断，请重试。".into())),
            );
            if matches!(self.page, Page::Home | Page::About) && self.busy.is_none() {
                self.snapshot = Snapshot::read(&self.root);
                return true;
            }
        }
        false
    }
}
