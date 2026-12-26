#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use codex_theme::{Result, links::SERVICE, registration};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
use std::{
    env, fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use theme_core::storage::atomic_write;
use zip::ZipArchive;

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
const FILES: [&str; 9] = [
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

// 老版就地升级时沿用已有记录。全新安装使用固定的当前用户目录。
fn location() -> Result<PathBuf> {
    let exe = env::current_exe().map_err(|_| "无法定位安装程序。")?;
    let mut dir = exe.parent().ok_or("安装路径无效。")?;
    // 在旧项目的 dist 目录中运行时，仍管理已有的本地服务。
    if dir.ends_with("dist")
        && let Some(parent) = dir.parent()
        && parent.join("apps/theme/Cargo.toml").is_file()
    {
        dir = parent;
    }
    if dir.join(".local/resident/port").is_file() && dir.join(SERVICE).is_file() {
        return Ok(dir.to_owned());
    }
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("找不到用户目录。")?)
            .join("Programs/CodexTheme"),
    )
}

// 仅安装编译时内嵌的白名单文件，不接受外部提供的路径。
fn extract(root: &Path, payload: &[u8], legacy: bool) -> Result<()> {
    let err = "安装包不完整或文件不可写。";
    let mut zip = ZipArchive::new(Cursor::new(payload)).map_err(|_| err)?;
    if zip.len() != FILES.len() {
        return Err(err.into());
    }
    fs::create_dir_all(root.join("assets/fonts")).map_err(|_| err)?;
    for name in FILES.iter().rev() {
        // 旧版程序目录可能也是源码目录，保留其字体、说明和许可文件。
        if legacy && *name != SERVICE {
            continue;
        }
        let mut bytes = vec![];
        zip.by_name(name)
            .map_err(|_| err)?
            .read_to_end(&mut bytes)
            .map_err(|_| err)?;
        atomic_write(&root.join(name), &bytes).map_err(|_| err)?;
    }
    Ok(())
}

fn run() -> Result<()> {
    if PAYLOAD.is_empty() {
        return Err("缺少交付资源，请使用 package.ps1 生成安装程序。".into());
    }
    let root = location()?;
    let folder = root.join(".local");
    let dir = folder.join("resident");
    let installed = dir.join("port").is_file();
    let legacy = installed && !folder.join("installed").is_file();
    let prompt=MessageDialog::new().set_title("Codex Theme").set_description(format!(
        "安装位置  {}\n\n安装将添加当前用户登录启动项，备份并调整桌面和开始菜单的 ChatGPT 快捷方式。通过这些入口启动会开启本机调试端口，其他本机程序也可能访问。仅在可信电脑上使用。不会重启当前客户端。\n\n卸载将还原入口并保留个人主题。",root.display()));
    let action = prompt
        .set_buttons(MessageButtons::YesNoCancelCustom(
            if installed {
                "更新或修复"
            } else {
                "安装"
            }
            .into(),
            "卸载".into(),
            "取消".into(),
        ))
        .show();
    let MessageDialogResult::Custom(action) = action else {
        return Ok(());
    };
    if action == "取消" {
        return Ok(());
    }
    if action == "卸载" {
        if !installed && !folder.join("installed").is_file() {
            return Err("未找到此目录的安装记录。".into());
        }
        registration::configure(&folder, false)?;
        if folder.join("installed").exists() {
            for name in FILES {
                let path = root.join(name);
                if path.is_file() {
                    fs::remove_file(path).map_err(|_| "入口已还原，但部分安装文件仍在使用。")?
                }
            }
            fs::remove_file(folder.join("installed")).map_err(|_| "清除安装记录失败。")?;
        }
        message("已还原登录启动项和快捷方式。保留的用户主题可在重新安装后使用。");
        return Ok(());
    }
    if action != "安装" && action != "更新或修复" {
        return Ok(());
    }
    codex_theme::windows::locate()?;
    fs::create_dir_all(&dir).map_err(|_| "无法写入安装目录。")?;
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("setup.lock"))
        .map_err(|_| "安装目录不可写。")?;
    guard.try_lock().map_err(|_| "已有安装任务。")?;
    if !installed
        && !folder.join("installed").is_file()
        && FILES.iter().any(|name| root.join(name).exists())
    {
        return Err("安装目录已有同名文件，已停止以免覆盖。".into());
    }
    let enabled = dir.join("enabled");
    let old = fs::read(&enabled).ok();
    if old.is_some() {
        fs::remove_file(&enabled).map_err(|_| "无法暂停服务。")?
    }
    let install = (|| {
        for _ in 0..150 {
            if !registration::service_running(&dir) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if registration::service_running(&dir) {
            return Err("服务仍在退出，请稍后重试。".into());
        }
        extract(&root, PAYLOAD, legacy)?;
        if !legacy {
            atomic_write(&folder.join("installed"), b"1").map_err(|_| "无法写入安装记录。")?;
        }
        registration::configure(&folder, true)?;
        Ok(())
    })();
    if let Err(err) = install {
        if let Some(bytes) = old {
            atomic_write(&enabled, &bytes).map_err(|_| "更新中断，请重新运行安装程序修复。")?;
            registration::configure(&folder, true)?;
        }
        return Err(err);
    }
    message(
        "Codex Theme 已启用。若当前窗口未连接，请在方便时完全退出 ChatGPT，再从已配置的桌面入口打开。前往设置 → 外观 → Codex Theme 导入主题。",
    );
    Ok(())
}

fn message(text: &str) {
    MessageDialog::new()
        .set_title("Codex Theme")
        .set_description(text)
        .show();
}

fn main() {
    if let Err(err) = run() {
        message(&err)
    }
}

#[test]
fn reject_empty_payload() {
    assert!(extract(tempfile::tempdir().unwrap().path(), &[], false).is_err())
}

// 对实际交付的安装器运行正式解包逻辑，只写临时目录，不触发登录项或快捷方式修改。
#[test]
#[ignore = "需要先执行 scripts/package.ps1"]
fn verify_delivery() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let target = if arch == "x64" {
        "x86_64-pc-windows-msvc"
    } else {
        "aarch64-pc-windows-msvc"
    };
    let release = root.join("target").join(target).join("release");
    let image = fs::read(root.join(format!("dist/CodexTheme-Setup-{arch}.exe"))).unwrap();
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
    let temp = tempfile::tempdir().unwrap();
    eprintln!("验证目录 {}", temp.path().display());
    extract(temp.path(), &image[start..end], false).unwrap();
    assert!(
        fs::read(temp.path().join(SERVICE)).unwrap() == fs::read(release.join(SERVICE)).unwrap()
    );
    for name in FILES.iter().filter(|n| n.starts_with("assets/")) {
        assert!(fs::read(temp.path().join(name)).unwrap() == fs::read(root.join(name)).unwrap());
    }
    let dir = temp.path().to_path_buf();
    temp.close().unwrap();
    assert!(!dir.exists());
}
