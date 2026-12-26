//! 安装器和后台更新共用的写入边界。快照只包含发行文件，不枚举个人目录。
use crate::{
    Result,
    changes::{self, Changes},
    links::SERVICE,
    registration, release, windows,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    thread,
    time::Duration,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const FILES: [&str; 9] = [
    SERVICE,
    "assets/fonts/GoogleSansCode.ttf",
    "assets/fonts/GoogleSansFlex.ttf",
    "assets/fonts/Inter.ttf",
    "assets/fonts/SarasaMonoSlabSC-Regular.ttf",
    "assets/fonts/SarasaUiSC-Regular.ttf",
    "assets/fonts/OFL.txt",
    "第三方许可.txt",
    "使用说明.txt",
];
pub const BACKUP: &str = "previous.zip.sha256";
const INVALID: &str = "安装包文件缺失、重复或超出限制。";
const DAMAGED: &str = "没有可用的上一版备份，或备份已损坏。";
pub(crate) const LIMIT: usize = 64 * 1024 * 1024;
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

    // 旧开发目录仅管理服务程序，绝不接管其余文件。
    fn write(&self, root: &Path, legacy: bool, changes: &mut Changes) -> Result<()> {
        if !legacy {
            fs::create_dir_all(root.join("assets/fonts")).map_err(|_| INVALID)?;
        }
        for &name in FILES.iter().rev() {
            if !legacy || name == SERVICE {
                changes.write(&root.join(name), self.files.get(name).ok_or(INVALID)?)?;
            }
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
    for name in FILES {
        if legacy && name != SERVICE {
            continue;
        }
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
    let mut names = if legacy {
        vec![SERVICE]
    } else {
        FILES.to_vec()
    };
    names.push("version");
    let mut files = unpack(archive, &names).map_err(|_| DAMAGED)?;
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
    release::compatible(&windows::locate()?.version)?;
    if next.version.is_none() && root.join(".local/resident/safe-mode").exists() {
        return Err("早期版本不支持安全模式，请先明确退出安全模式。".into());
    }
    install(root, next, legacy, rollback, |folder, changes| {
        registration::configure(folder, Some(changes), next.version())
    })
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
        changes.remove(&dir.join("enabled"))?;
        for _ in 0..150 {
            if !registration::service_running(&dir) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if registration::service_running(&dir) {
            return Err("服务仍在退出，请稍后重试。".into());
        }
        next.write(root, legacy, &mut changes)?;
        if !legacy {
            changes.write(&folder.join("installed"), b"1")?
        }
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
                for name in FILES {
                    fs::write(root.join(name), b"old").unwrap();
                }
                fs::write(dir.join("enabled"), b"45678").unwrap();
                if !legacy {
                    fs::write(&marker, b"1").unwrap();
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
mod delivery {
    use super::*;

    // 用真实文件大小检验快照上限与同版修复，使用模拟注册器，不启动发行版程序。
    #[test]
    #[ignore = "需要先执行 scripts/package.ps1"]
    fn verify_delivery_backup() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let image =
            fs::read(root.join(format!("dist/CodexTheme-Setup-{}.exe", release::ARCH))).unwrap();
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
        let bundle = Bundle::embedded(&image[start..end]).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let guard = lock(root).unwrap();
        let run = |next: &Bundle, rollback| install(root, next, false, rollback, |_, _| Ok(()));
        run(&bundle, false).unwrap();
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
        for name in FILES {
            assert!(fs::read(root.join(name)).unwrap() == bundle.files[name])
        }
        drop(guard);
        tmp.close().unwrap();
    }
}
