//! 安装期间只记录实际改动的文件和登录项，失败时逆序撤销，保留并发的外部修改。
use crate::{Result, login::Login, storage};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

struct FileChange {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

enum Change {
    File(FileChange),
    Login(Login),
    RemovedLogin(Login),
    Registry(crate::integration::Undo),
}

/// 单次安装或修复共享的变更记录。成功时直接释放快照。
#[derive(Default)]
pub struct Changes(Vec<Change>);

const ERROR: &str = "安装文件不可读写，请检查文件占用、权限和磁盘空间。";
const CONFLICT: &str = "文件被其他程序修改，已保留现场。";

// 只备份普通文件，避免读取被替换为重解析点或异常过大的安装文件。
pub(crate) fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(m)
            if m.is_file()
                && m.file_attributes() & 0x400 == 0
                && m.len() <= crate::deployment::LIMIT as u64 =>
        {
            fs::read(path).map(Some).map_err(|_| ERROR.into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(ERROR.into()),
    }
}

// 新建入口时必须独占创建，避免覆盖检查后出现的同名文件。
fn put(path: &Path, exists: bool, bytes: Option<&[u8]>) -> Result<()> {
    match bytes {
        None => fs::remove_file(path).map_err(|_| ERROR.into()),
        Some(data) if exists => storage::atomic_write(path, data).map_err(|_| ERROR.into()),
        Some(data) => {
            let mut file = fs::File::create_new(path).map_err(|_| ERROR)?;
            if file.write_all(data).is_err() {
                drop(file);
                fs::remove_file(path).map_err(|_| "新文件写入失败，未能清除残留文件。")?;
                return Err(ERROR.into());
            }
            Ok(())
        }
    }
}

impl Changes {
    /// 仅在路径不存在时新建入口，不覆盖并发创建的同名文件。
    pub(crate) fn create(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.update(path, None, Some(bytes))
    }

    /// 外部注册项与文件在同一事务中逆序撤销。
    pub(crate) fn registry(&mut self, undo: crate::integration::Undo) {
        self.0.push(Change::Registry(undo));
    }

    /// 替换安装器自身的文件，未改变时跳过写入。
    pub fn write(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.update(path, read(path)?, Some(bytes))
    }

    /// 暂停常驻前记录原启用标记。
    pub fn remove(&mut self, path: &Path) -> Result<()> {
        self.update(path, read(path)?, None)
    }

    /// 仅为本次新建的登录项登记撤销操作。
    pub(crate) fn register(&mut self, login: Login) -> Result<()> {
        if login.ensure()? {
            self.0.push(Change::Login(login));
        }
        Ok(())
    }

    /// 只撤销本服务所属的登录项，失败恢复时继续检查目标是否冲突。
    pub(crate) fn unregister(&mut self, login: Login) -> Result<()> {
        if login.matches()? {
            login.remove()?;
            self.0.push(Change::RemovedLogin(login));
        }
        Ok(())
    }

    /// 快捷方式和备份仅允许从刚校验过的原始内容更新或删除。
    pub(crate) fn checked(
        &mut self,
        path: &Path,
        before: Vec<u8>,
        bytes: Option<&[u8]>,
    ) -> Result<()> {
        if read(path)?.as_ref() != Some(&before) {
            return Err(CONFLICT.into());
        }
        self.update(path, Some(before), bytes)
    }

    fn update(&mut self, path: &Path, before: Option<Vec<u8>>, bytes: Option<&[u8]>) -> Result<()> {
        if before.as_deref() != bytes {
            // 已安装的 CLI 和管理器可能正在卸载或回退自身。先移走当前映像，
            // 退出时由系统回收旧副本，原路径可立即用于写入或失败恢复。
            if before.is_some() && std::env::current_exe().is_ok_and(|exe| exe == path) {
                self_replace::self_delete_outside_path(path.parent().ok_or(ERROR)?)
                    .map_err(|_| "无法移除正在运行的管理程序，请从安装包重试。")?;
                self.0.push(Change::File(FileChange {
                    path: path.into(),
                    before,
                    after: None,
                }));
                if let Some(data) = bytes {
                    self.create(path, data)?;
                }
                return Ok(());
            }
            put(path, before.is_some(), bytes).map_err(|error| {
                if path.ends_with(crate::deployment::MANAGER) {
                    "无法写入管理程序。请关闭其他 Codex Theme 管理窗口后重试。".to_owned()
                } else {
                    error
                }
            })?;
            self.0.push(Change::File(FileChange {
                path: path.to_owned(),
                before,
                after: bytes.map(Vec::from),
            }));
        }
        Ok(())
    }

    /// 单个文件被外部修改时继续恢复其余文件，并报告未完成的还原。
    pub fn rollback(self) -> Result<()> {
        let mut result = Ok(());
        for item in self.0.into_iter().rev() {
            let change = match item {
                Change::File(file) => file,
                Change::Registry(undo) => {
                    if undo.restore().is_err() {
                        result = Err("系统入口已被修改或无法还原，请检查安装。".into());
                    }
                    continue;
                }
                Change::Login(login) => {
                    if login.remove().is_err() {
                        result = Err("登录项已被修改或无法还原，请检查启动设置。".into());
                    }
                    continue;
                }
                Change::RemovedLogin(login) => {
                    if login.ensure().is_err() {
                        result = Err("登录项无法恢复，请检查启动设置。".into());
                    }
                    continue;
                }
            };
            if read(&change.path).ok().as_ref() != Some(&change.after)
                || put(
                    &change.path,
                    change.after.is_some(),
                    change.before.as_deref(),
                )
                .is_err()
            {
                result = Err("部分文件被占用或更改，未完全还原，请检查后重新运行安装器。".into());
            }
        }
        result
    }
}

#[test]
fn rollback_preserves_concurrent_edits_and_reverses_repeated_writes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("enabled");
    let other = dir.path().join("changed");
    fs::write(&file, b"old").unwrap();
    let mut changes = Changes::default();
    changes.remove(&file).unwrap();
    changes.write(&file, b"new").unwrap();
    changes.write(&other, b"ours").unwrap();
    fs::write(&other, b"user").unwrap();
    assert!(changes.rollback().is_err());
    assert_eq!(fs::read(file).unwrap(), b"old");
    assert_eq!(fs::read(other).unwrap(), b"user");
}
