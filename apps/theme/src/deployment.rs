//! 安装器和后台更新共用的写入边界。快照只包含发行文件，不枚举个人目录。
use crate::{
    Result,
    changes::{self, Changes},
    links::SERVICE,
    registration, release,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const MANAGER: &str = "CodexTheme.exe";
pub const CLI: &str = "bin/codex-theme.exe";
pub const FILES: [&str; 11] = [
    SERVICE,
    "assets/fonts/GoogleSansCode.ttf",
    "assets/fonts/GoogleSansFlex.ttf",
    "assets/fonts/Inter.ttf",
    "assets/fonts/SarasaMonoSlabSC-Regular.ttf",
    "assets/fonts/SarasaUiSC-Regular.ttf",
    "assets/fonts/OFL.txt",
    "第三方许可.txt",
    "使用说明.txt",
    CLI,
    MANAGER,
];
// 前九项保持 v0.4 及更早版本的顺序，兼容已有快照。
const ORIGINAL: usize = 9;

/// 安装类型只由已提交的安装记录决定。旧记录没有图形管理程序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Full,
    ServiceOnly,
}

impl Mode {
    /// 标识和文件在同一个安装事务中更新。无法识别的标识禁止写入。
    pub fn read(root: &Path) -> Result<Option<Self>> {
        let files = owned(root)?;
        Ok(if files.is_empty() {
            None
        } else if files.contains(&MANAGER) {
            Some(Self::Full)
        } else {
            Some(Self::ServiceOnly)
        })
    }

    fn marker(self) -> &'static [u8] {
        match self {
            Self::Full => b"full",
            Self::ServiceOnly => b"service-only",
        }
    }
}

/// 返回安装记录实际拥有的文件，防止清理旧版目录中的同名第三方文件。
pub fn owned(root: &Path) -> Result<&'static [&'static str]> {
    Ok(
        match changes::read(&root.join(".local/installed"))?.as_deref() {
            Some(b"full") => &FILES,
            Some(b"1") => &FILES[..ORIGINAL],
            Some(b"service-only") => &FILES[..FILES.len() - 1],
            None => &[],
            _ => return Err("安装模式记录异常，已停止操作。".into()),
        },
    )
}
pub const BACKUP: &str = "previous.zip.sha256";
pub const REPAIR: &str = "desktop-repair.zip.sha256";
const INVALID: &str = "安装包文件缺失、重复或超出限制。";
const DAMAGED: &str = "没有可用的上一版备份，或备份已损坏。";
pub(crate) const LIMIT: usize = 96 * 1024 * 1024;
pub(crate) type Files = BTreeMap<String, Vec<u8>>;

// ZIP 名称只做精确匹配，绝不拼接归档中的路径。限制实际解压总量和各项大小。
pub(crate) fn unpack(bytes: &[u8], names: &[&str]) -> Result<Files> {
    // zip 按名称索引，额外核对中央目录记录数，拒绝重名。
    if bytes.len() < 22
        || &bytes[bytes.len() - 22..][..4] != b"PK\x05\x06"
        || u16::from_le_bytes(bytes[bytes.len() - 12..][..2].try_into().unwrap()) as usize
            != names.len()
    {
        return Err(INVALID.into());
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    if zip.len() != names.len() {
        return Err(INVALID.into());
    }
    let mut files = Files::new();
    let mut left = LIMIT;
    for &name in names {
        let entry = zip.by_name(name).map_err(|_| INVALID)?;
        let size = entry.size();
        let max = left.min(if name == "manifest.json" || name == "version" {
            8192
        } else {
            32 * 1024 * 1024
        });
        if size == 0 || size > max as u64 || !entry.is_file() {
            return Err(INVALID.into());
        }
        let mut data = Vec::new();
        entry
            .take(size + 1)
            .read_to_end(&mut data)
            .map_err(|_| INVALID)?;
        if data.len() as u64 != size {
            return Err(INVALID.into());
        }
        left -= data.len();
        files.insert(name.into(), data);
    }
    Ok(files)
}

/// 已校验的发行文件。无版本号仅用于恢复早期安装。
pub struct Bundle {
    pub(crate) version: Option<String>,
    pub(crate) files: Files,
}

impl Bundle {
    /// 安装前按目标模式裁剪，服务模式永远不写入或启动桌面程序。
    pub fn select(mut self, mode: Mode) -> Result<Self> {
        if mode == Mode::ServiceOnly {
            self.files.remove(MANAGER);
        } else if !self.files.contains_key(MANAGER) {
            return Err("此版本没有图形管理程序。".into());
        }
        Ok(self)
    }

    /// 回退包的文件白名单同时表示其原始安装模式。
    pub fn mode(&self) -> Mode {
        if self.files.contains_key(MANAGER) {
            Mode::Full
        } else {
            Mode::ServiceOnly
        }
    }

    fn names(&self) -> &'static [&'static str] {
        if self.files.contains_key(MANAGER) {
            &FILES
        } else if self.files.contains_key(CLI) {
            &FILES[..FILES.len() - 1]
        } else {
            &FILES[..ORIGINAL]
        }
    }
    /// 读取由打包脚本内嵌的完整离线安装包。
    pub fn embedded(bytes: &[u8]) -> Result<Self> {
        Ok(Self {
            version: Some(release::CURRENT.into()),
            files: unpack(bytes, &FILES)?,
        })
    }

    /// 返回目标版本，供命令行报告使用。
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// 只读核对发行文件，供实际交付物检验使用。
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(Vec::as_slice)
    }

    // 仅完整版保留与已安装版本严格匹配的离线修复材料，不含用户数据。
    fn cache(&self, root: &Path, changes: &mut Changes) -> Result<()> {
        let path = root.join(".local").join(REPAIR);
        if self.mode() != Mode::Full {
            return changes.remove(&path);
        }
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        for name in FILES {
            zip.start_file(name, options).map_err(|_| INVALID)?;
            zip.write_all(self.files.get(name).ok_or(INVALID)?)
                .map_err(|_| INVALID)?;
        }
        let mut data = zip.finish().map_err(|_| INVALID)?.into_inner();
        data.extend_from_slice(release::digest(&data).as_bytes());
        changes.write(&path, &data)
    }

    /// 仅用于已安装的管理器，旧程序和损坏缓存均回到原始安装包修复。
    pub fn local_repair(root: &Path) -> Result<Self> {
        let err = "离线修复材料缺失、损坏或版本不一致，请用同版或新版完整安装包修复。";
        if Mode::read(root)? != Some(Mode::Full)
            || installed_version(root).as_deref() != Some(release::CURRENT)
        {
            return Err(err.into());
        }
        let bytes = changes::read(&root.join(".local").join(REPAIR))?.ok_or(err)?;
        let (data, hash) = bytes.split_at(bytes.len().checked_sub(64).ok_or(err)?);
        if release::digest(data).as_bytes() != hash {
            return Err(err.into());
        }
        Self::embedded(data).map_err(|_| err.into())
    }

    // 旧开发目录仅管理服务程序，绝不接管其余文件。
    fn write(&self, root: &Path, legacy: bool, changes: &mut Changes) -> Result<()> {
        if legacy {
            changes.write(&root.join(SERVICE), self.files.get(SERVICE).ok_or(INVALID)?)?;
        } else {
            let before = owned(root)?;
            let after = self.names();
            fs::create_dir_all(root.join("assets/fonts")).map_err(|_| INVALID)?;
            if after.contains(&CLI) {
                fs::create_dir_all(root.join("bin")).map_err(|_| INVALID)?;
            }
            for name in before.iter().filter(|n| !after.contains(n)) {
                changes.remove(&root.join(name))?;
            }
            for &name in after.iter().rev() {
                if matches!(name, CLI | MANAGER)
                    && !before.contains(&name)
                    && root.join(name).exists()
                {
                    return Err(format!("安装目录已有不属于本安装的 {name}，请先核对。"));
                }
                changes.write(&root.join(name), self.files.get(name).ok_or(INVALID)?)?;
            }
            let marker = if after.len() == ORIGINAL {
                b"1"
            } else {
                self.mode().marker()
            };
            changes.write(&root.join(".local/installed"), marker)?;
        }
        let version = root.join(".local/version");
        if let Some(value) = &self.version {
            changes.write(&version, value.as_bytes())?
        } else {
            changes.remove(&version)?
        }
        Ok(())
    }
}

/// 获取记录的发行版本。未标记的早期安装保留未知状态。
pub fn installed_version(root: &Path) -> Option<String> {
    fs::read_to_string(root.join(".local/version"))
        .ok()
        .filter(|v| release::version(v).is_some())
}

// 备份和摘要通过同一次原子替换落盘。相同程序修复时保留上次真正升级前的快照。
fn save_previous(root: &Path, legacy: bool, next: &Bundle, changes: &mut Changes) -> Result<()> {
    let Some(previous) = changes::read(&root.join(SERVICE))? else {
        return Ok(());
    };
    if next.files.get(SERVICE) == Some(&previous) {
        return Ok(());
    }
    let err = "无法保存上一个版本，已停止更新。";
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let version = installed_version(root).unwrap_or_else(|| "unknown".into());
    zip.start_file("version", options).map_err(|_| err)?;
    zip.write_all(version.as_bytes()).map_err(|_| err)?;
    let names = if legacy { &[SERVICE][..] } else { owned(root)? };
    for &name in names {
        let data;
        let bytes = if name == SERVICE {
            &previous
        } else {
            // 残缺安装允许用完整安装包修复，不用残缺快照覆盖有效备份。
            let Some(content) = changes::read(&root.join(name))? else {
                return Ok(());
            };
            data = content;
            &data
        };
        if bytes.is_empty() {
            return Ok(());
        }
        zip.start_file(name, options).map_err(|_| err)?;
        zip.write_all(bytes).map_err(|_| err)?;
    }
    let mut bytes = zip.finish().map_err(|_| err)?.into_inner();
    bytes.extend_from_slice(release::digest(&bytes).as_bytes());
    if bytes.len() > LIMIT {
        return Err(err.into());
    }
    changes.write(&root.join(".local").join(BACKUP), &bytes)
}

/// 只恢复当前目录、当前安装类型对应的上一份发行文件。
pub fn previous(root: &Path, legacy: bool) -> Result<Bundle> {
    let bytes = changes::read(&root.join(".local").join(BACKUP))?.ok_or(DAMAGED)?;
    let (archive, hash) = bytes.split_at(bytes.len().checked_sub(64).ok_or(DAMAGED)?);
    if release::digest(archive).as_bytes() != hash {
        return Err(DAMAGED.into());
    }
    // 仅接受完整、仅服务、旧版受管或旧开发目录四种精确白名单。
    let mut files = if legacy {
        unpack(archive, &[SERVICE, "version"]).map_err(|_| DAMAGED)?
    } else {
        (ORIGINAL..=FILES.len())
            .find_map(|n| {
                let mut names = FILES[..n].to_vec();
                names.push("version");
                unpack(archive, &names).ok()
            })
            .ok_or(DAMAGED)?
    };
    let version =
        String::from_utf8(files.remove("version").ok_or(DAMAGED)?).map_err(|_| DAMAGED)?;
    let version = match version.as_str() {
        "unknown" => None,
        v if release::version(v).is_some() => Some(version),
        _ => return Err(DAMAGED.into()),
    };
    Ok(Bundle { version, files })
}

/// 安装器与面板工作进程互斥。调用方持锁后重新读取版本与安装状态。
pub fn lock(root: &Path) -> Result<fs::File> {
    // 不沿受管子目录中的联接点写入外部路径，尤其要保护卸载时的 bin 和字体目录。
    use std::os::windows::fs::MetadataExt;
    for name in [".local", ".local/resident", "assets", "assets/fonts", "bin"] {
        match fs::symlink_metadata(root.join(name)) {
            Ok(m) if m.is_dir() && m.file_attributes() & 0x400 == 0 => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(format!("安装子目录 {name} 不是普通目录，已停止操作。")),
        }
    }
    let dir = root.join(".local/resident");
    fs::create_dir_all(&dir).map_err(|_| "无法写入安装目录。")?;
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("setup.lock"))
        .map_err(|_| "安装目录不可写。")?;
    guard.try_lock().map_err(|_| "已有安装任务。")?;
    Ok(guard)
}

/// 安装、更新或主动回退。调用者已经持有安装锁。
pub fn activate(root: &Path, next: &Bundle, legacy: bool, rollback: bool) -> Result<()> {
    registration::check_client(root)?;
    if next.version.is_none() && root.join(".local/resident/safe-mode").exists() {
        return Err("早期版本不支持安全模式，请先明确退出安全模式。".into());
    }
    let before = Mode::read(root)?;
    let had_cli = owned(root)?.contains(&CLI);
    let integrated = !legacy && next.files.contains_key(CLI);
    let result = install(root, next, legacy, rollback, |folder, changes| {
        if !legacy {
            crate::integration::sync(
                root,
                before == Some(Mode::Full),
                integrated.then(|| next.mode()),
                next.version(),
                changes,
            )?;
        }
        registration::configure(folder, changes, false, next.version())
    });
    if !legacy && result.is_ok() && had_cli != integrated {
        crate::integration::notify_environment();
    }
    result
}

// 在停服前完成快照。验活是事务的最后一步，失败后先还原文件，再恢复原运行状态。
fn install(
    root: &Path,
    next: &Bundle,
    legacy: bool,
    rollback: bool,
    register: impl FnOnce(&Path, &mut Changes) -> Result<()>,
) -> Result<()> {
    let folder = root.join(".local");
    let dir = folder.join("resident");
    let running = registration::service_running(&dir);
    let mut changes = Changes::default();
    let result = (|| {
        if !rollback && (legacy || folder.join("installed").is_file()) {
            save_previous(root, legacy, next, &mut changes)?
        }
        // 离线压缩可能耗时，在停服之前完成。
        if !legacy {
            next.cache(root, &mut changes)?;
        }
        registration::suspend(&dir, &mut changes)?;
        next.write(root, legacy, &mut changes)?;
        register(&folder, &mut changes)
    })();
    if let Err(error) = result {
        changes.rollback().map_err(|why| format!("{error} {why}"))?;
        if running && dir.join("enabled").is_file() {
            registration::resume(&folder)
                .map_err(|why| format!("{error} 已还原文件，旧服务恢复失败。{why}"))?;
        }
        return Err(format!("{error} 已撤销本次安装变更。"));
    }
    if rollback {
        // 服务验活成功后才消费快照，失败或意外退出时仍可重试。
        fs::remove_file(folder.join(BACKUP)).map_err(|_| "已回退，上一版备份清理失败。")?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_empty_payload() {
        assert!(Bundle::embedded(&[]).is_err());
    }
    // 按正式文件表构造微型安装包，不执行其中的服务程序。
    #[cfg(test)]
    fn test_package() -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in FILES {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"new").unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn mode_switch_repair_and_rollback_keep_personal_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let _lock = lock(root).unwrap();
        let dir = root.join(".local/resident");
        let marker = root.join(".local/installed");
        let cache = root.join(".local").join(REPAIR);
        fs::write(dir.join("choice"), b"custom").unwrap();
        let package = |mode| {
            Bundle::embedded(&test_package())
                .unwrap()
                .select(mode)
                .unwrap()
        };
        let run = |next: &Bundle, fail: bool| {
            install(root, next, false, false, |_, _| {
                if fail {
                    Err("模拟验活失败".into())
                } else {
                    Ok(())
                }
            })
        };
        let lite = package(Mode::ServiceOnly);
        let full = package(Mode::Full);
        run(&lite, false).unwrap();
        assert_eq!(owned(root).unwrap().len(), 10);
        assert!(!root.join(MANAGER).exists() && !cache.exists());
        assert!(root.join(CLI).is_file());
        assert!(run(&full, true).is_err());
        assert_eq!(Mode::read(root).unwrap(), Some(Mode::ServiceOnly));
        assert!(!root.join(MANAGER).exists() && !cache.exists());
        run(&full, false).unwrap();
        assert!(root.join(MANAGER).is_file() && cache.is_file());
        fs::remove_file(root.join(FILES[1])).unwrap();
        let local = Bundle::local_repair(root).unwrap();
        run(&local, false).unwrap();
        assert_eq!(fs::read(root.join(FILES[1])).unwrap(), b"new");
        assert!(run(&lite, true).is_err());
        assert_eq!(Mode::read(root).unwrap(), Some(Mode::Full));
        assert!(root.join(MANAGER).is_file() && cache.is_file());
        fs::write(&cache, b"broken").unwrap();
        assert!(Bundle::local_repair(root).is_err());
        run(&lite, false).unwrap();
        assert!(!root.join(MANAGER).exists() && !cache.exists());
        fs::write(marker, b"future-mode").unwrap();
        assert!(run(&full, false).is_err());
        assert_eq!(fs::read(dir.join("choice")).unwrap(), b"custom");
    }

    #[test]
    fn migrate_and_rollback_original_nine_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let _lock = lock(root).unwrap();
        fs::create_dir_all(root.join("assets/fonts")).unwrap();
        for name in &FILES[..ORIGINAL] {
            fs::write(root.join(name), b"old").unwrap();
        }
        fs::write(root.join(".local/installed"), b"1").unwrap();
        fs::write(root.join(".local/version"), b"0.4.0").unwrap();
        let full = Bundle::embedded(&test_package()).unwrap();
        let run = |next: &Bundle, rollback| install(root, next, false, rollback, |_, _| Ok(()));
        fs::write(root.join(MANAGER), b"other").unwrap();
        assert!(run(&full, false).is_err());
        assert_eq!(fs::read(root.join(MANAGER)).unwrap(), b"other");
        fs::remove_file(root.join(MANAGER)).unwrap();
        run(&full, false).unwrap();
        let snapshot = previous(root, false).unwrap();
        assert_eq!(snapshot.version(), Some("0.4.0"));
        run(&snapshot, true).unwrap();
        assert_eq!(owned(root).unwrap().len(), ORIGINAL);
        assert!(!root.join(MANAGER).exists() && !root.join(CLI).exists());
        assert_eq!(fs::read(root.join(SERVICE)).unwrap(), b"old");
    }

    #[test]
    fn restore_fresh_update_and_legacy_after_registration_failure() {
        for (installed, legacy) in [(false, false), (true, false), (true, true)] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            let dir = root.join(".local/resident");
            let marker = root.join(".local/installed");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("choice"), b"personal").unwrap();
            if installed {
                fs::create_dir_all(root.join("assets/fonts")).unwrap();
                fs::create_dir_all(root.join("bin")).unwrap();
                for name in FILES {
                    fs::write(root.join(name), b"old").unwrap();
                }
                fs::write(dir.join("enabled"), b"45678").unwrap();
                if !legacy {
                    fs::write(&marker, b"full").unwrap();
                }
            }
            let err = install(
                root,
                &Bundle::embedded(&test_package()).unwrap(),
                legacy,
                false,
                |_, changes| {
                    assert_eq!(fs::read(root.join(SERVICE)).unwrap(), b"new");
                    assert_eq!(
                        fs::read(root.join(FILES[1])).unwrap(),
                        if legacy { b"old" } else { b"new" }
                    );
                    changes.write(&dir.join("enabled"), b"45679")?;
                    changes.write(&dir.join("desktop.original"), b"backup")?;
                    Err("模拟注册失败".into())
                },
            )
            .unwrap_err();
            assert!(err.contains("模拟注册失败"));
            for name in FILES {
                if installed {
                    assert_eq!(fs::read(root.join(name)).unwrap(), b"old");
                } else {
                    assert!(!root.join(name).exists());
                }
            }
            assert_eq!(marker.exists(), installed && !legacy);
            assert_eq!(
                fs::read(dir.join("enabled")).ok(),
                installed.then(|| b"45678".to_vec())
            );
            assert_eq!(fs::read(dir.join("choice")).unwrap(), b"personal");
            assert!(!dir.join("desktop.original").exists());
        }
    }

    #[test]
    fn restore_previous_resources_on_partial_extraction() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join(".local/resident")).unwrap();
        fs::write(root.join("使用说明.txt"), b"original").unwrap();
        fs::create_dir(root.join("assets")).unwrap();
        fs::create_dir(root.join("assets/fonts")).unwrap();
        fs::create_dir(root.join("assets/fonts/OFL.txt")).unwrap();
        assert!(
            install(
                root,
                &Bundle::embedded(&test_package()).unwrap(),
                false,
                false,
                |_, _| panic!("解压失败应提前返回")
            )
            .is_err()
        );
        assert!(!root.join("第三方许可.txt").exists());
        assert_eq!(fs::read(root.join("使用说明.txt")).unwrap(), b"original");
        assert!(root.join("assets/fonts/OFL.txt").is_dir());
    }

    #[test]
    fn rollback_and_failed_activation_preserve_user_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let _lock = lock(root).unwrap();
        assert!(lock(root).is_err());
        let dir = root.join(".local/resident");
        fs::create_dir(dir.join("themes")).unwrap();
        for name in [
            "choice",
            "themes/user-demo.cdtheme",
            "safe-mode",
            "auto-check",
        ] {
            fs::write(dir.join(name), b"user").unwrap();
        }
        let mut first = Bundle::embedded(&test_package()).unwrap();
        first.version = Some("0.1.0".into());
        let run = |next: &Bundle, rollback, fail| {
            install(root, next, false, rollback, |_, changes| {
                changes.write(&dir.join("enabled"), b"45678")?;
                if fail {
                    Err("验活失败".into())
                } else {
                    Ok(())
                }
            })
        };
        run(&first, false, false).unwrap();
        let mut second = Bundle::embedded(&test_package()).unwrap();
        second.version = Some("0.2.0".into());
        second.files.insert(SERVICE.into(), b"second".to_vec());
        second.files.insert(FILES[1].into(), b"font2".to_vec());
        run(&second, false, false).unwrap();
        run(&second, false, false).unwrap();
        let mut third = Bundle::embedded(&test_package()).unwrap();
        third.version = Some("0.3.0".into());
        assert!(run(&third, false, true).is_err());
        assert_eq!(installed_version(root), second.version);
        assert_eq!(fs::read(root.join(SERVICE)).unwrap(), b"second");
        assert!(run(&previous(root, false).unwrap(), true, true).is_err());
        assert_eq!(fs::read(root.join(FILES[1])).unwrap(), b"font2");
        let path = root.join(".local").join(BACKUP);
        let original = fs::read(&path).unwrap();
        fs::write(&path, &original[1..]).unwrap();
        assert!(previous(root, false).is_err());
        fs::write(&path, original).unwrap();
        run(&previous(root, false).unwrap(), true, false).unwrap();
        assert_eq!(installed_version(root), first.version);
        for name in FILES {
            assert_eq!(fs::read(root.join(name)).unwrap(), b"new")
        }
        assert!(previous(root, false).is_err());
        for name in [
            "choice",
            "themes/user-demo.cdtheme",
            "safe-mode",
            "auto-check",
        ] {
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"user");
        }
    }
}
#[cfg(test)]
pub(crate) mod delivery {
    use super::*;

    // 只解析测试交付物的数据区，不执行旧安装器。
    pub(crate) fn delivery(folder: &Path) -> Bundle {
        let image =
            fs::read(folder.join(format!("CodexTheme-Setup-{}.exe", release::ARCH))).unwrap();
        let start = image
            .windows(30 + SERVICE.len())
            .position(|v| v.starts_with(b"PK\x03\x04") && v.ends_with(SERVICE.as_bytes()))
            .unwrap();
        let end = image[start..]
            .windows(4)
            .position(|v| v == b"PK\x05\x06")
            .unwrap()
            + start
            + 22;
        let mut bundle = Bundle::embedded(&image[start..end]).unwrap();
        let mut archive = ZipArchive::new(
            fs::File::open(folder.join(format!("CodexTheme-Update-{}.zip", release::ARCH)))
                .unwrap(),
        )
        .unwrap();
        let manifest: serde_json::Value =
            serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
        for (name, bytes) in &bundle.files {
            assert_eq!(
                manifest["files"][name],
                release::digest(bytes),
                "{name} 摘要不匹配"
            );
        }
        bundle.version = Some(manifest["version"].as_str().unwrap().to_owned());
        bundle
    }

    // 在临时目录走真实快照、原子替换与回退，仅模拟最后的注册和超时。
    #[test]
    #[ignore = "需要 dist/v0.5.0 和 dist 下两套实际发行文件"]
    fn isolated_delivery_upgrade() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist");
        let old = delivery(&dist.join("v0.5.0"));
        let new = delivery(&dist);
        assert_eq!(old.version(), Some("0.5.0"));
        assert_eq!(new.version(), Some(release::CURRENT));
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let guard = lock(root).unwrap();
        let run = |b: &Bundle, rollback| install(root, b, false, rollback, |_, _| Ok(()));
        run(&old, false).unwrap();
        let personal = root.join(".local/resident/choice");
        fs::create_dir_all(personal.parent().unwrap()).unwrap();
        fs::write(&personal, b"fixture").unwrap();
        assert!(
            install(root, &new, false, false, |_, _| Err("模拟验活超时".into()))
                .unwrap_err()
                .contains("模拟验活超时")
        );
        assert_eq!(installed_version(root), old.version);
        assert_eq!(fs::read(root.join(SERVICE)).unwrap(), old.files[SERVICE]);
        run(&new, false).unwrap();
        let backup = previous(root, false).unwrap();
        assert!(backup.files == old.files);
        run(&backup, true).unwrap();
        assert_eq!(installed_version(root), old.version);
        assert!(previous(root, false).is_err());
        for name in FILES {
            assert!(fs::read(root.join(name)).unwrap() == old.files[name])
        }
        run(&new, false).unwrap();
        fs::remove_file(root.join(".local").join(BACKUP)).unwrap();
        fs::remove_file(root.join(SERVICE)).unwrap();
        let repair = Bundle::local_repair(root).unwrap();
        run(&repair, false).unwrap();
        assert!(fs::read(root.join(SERVICE)).unwrap() == new.files[SERVICE]);
        run(&new.select(Mode::ServiceOnly).unwrap(), false).unwrap();
        assert_eq!(Mode::read(root).unwrap(), Some(Mode::ServiceOnly));
        assert!(!root.join(MANAGER).exists());
        run(&delivery(&dist), false).unwrap();
        assert_eq!(Mode::read(root).unwrap(), Some(Mode::Full));
        assert_eq!(fs::read(&personal).unwrap(), b"fixture");
        drop(guard);
        tmp.close().unwrap();
    }

    // 用真实文件大小检验快照上限与同版修复，使用模拟注册器，不启动发行版程序。
    #[test]
    #[ignore = "需要先执行 scripts/package.ps1"]
    fn verify_delivery_backup() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist");
        let bundle = delivery(&root);
        assert_eq!(bundle.version(), Some(release::CURRENT));
        // 检查安装器内的发行服务，防止试验脚本或开发期开关随包交付。
        let image = String::from_utf8_lossy(&bundle.files[SERVICE]);
        assert!(image.contains("__codexThemeBridge"));
        for marker in [
            "turn/plan/updated",
            "mcp-notification",
            "task-plans.db",
            "__codexThemePlans",
        ] {
            assert!(image.contains(marker), "缺少正式清单组件 {marker}");
        }
        for marker in [
            "__trialAck",
            "HISTORY_HOLD",
            "CodexThemeReplay",
            "__themePilot",
            "__themePlanTrial",
            "THEME_TEST_PLAN",
            "THEME_TEST_HUB",
            "THEME_TEST_SAMPLE",
        ] {
            assert!(!image.contains(marker), "发现试验标识 {marker}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let guard = lock(root).unwrap();
        let run = |next: &Bundle, rollback| install(root, next, false, rollback, |_, _| Ok(()));
        run(&bundle, false).unwrap();
        let history = root.join(".local/data/task-plans.db");
        fs::create_dir_all(history.parent().unwrap()).unwrap();
        fs::write(&history, b"private").unwrap();
        let mut changed = Bundle {
            version: Some("9.9.9".into()),
            files: bundle.files.clone(),
        };
        changed
            .files
            .insert(SERVICE.into(), b"replacement".to_vec());
        run(&changed, false).unwrap();
        let backup = previous(root, false).unwrap();
        assert!(backup.files == bundle.files);
        run(&backup, true).unwrap();
        assert_eq!(fs::read(history).unwrap(), b"private");
        for name in FILES {
            assert!(fs::read(root.join(name)).unwrap() == bundle.files[name])
        }
        drop(guard);
        tmp.close().unwrap();
    }
}
