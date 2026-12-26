#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use codex_theme::{
    Result,
    deployment::{self, Bundle, FILES},
    links::SERVICE,
    maintenance, registration, release,
};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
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

// 同一入口处理交互确认和显式 Agent 命令，锁内再次检查状态。
fn execute(root: &Path, action: &str) -> Result<Value> {
    let folder = root.join(".local");
    let dir = folder.join("resident");
    if action != "install" && !dir.join("port").is_file() && !folder.join("installed").is_file() {
        return Err("未找到此目录的安装记录。".into());
    }
    let _guard = deployment::lock(root)?;
    let installed = dir.join("port").is_file();
    let managed = folder.join("installed").is_file();
    let legacy = installed && !managed;
    let old = deployment::installed_version(root);
    if action == "uninstall" {
        if !installed && !managed {
            return Err("未找到此目录的安装记录。".into());
        }
        registration::configure(&folder, None, None)?;
        if managed {
            for name in FILES {
                let path = root.join(name);
                if path.is_file() {
                    fs::remove_file(path).map_err(|_| "入口已还原，但部分安装文件仍在使用。")?
                }
            }
            fs::remove_file(folder.join("installed")).map_err(|_| "清除安装记录失败。")?;
        }
        for name in [
            "version",
            deployment::BACKUP,
            maintenance::WORKER,
            "resident/last-update",
        ] {
            let path = folder.join(name);
            if path.is_file() {
                fs::remove_file(path).map_err(|_| "清除维护文件失败。")?
            }
        }
        return Ok(json!({"installedVersion":null}));
    }
    if action == "install"
        && (installed || managed || FILES.iter().any(|name| root.join(name).exists()))
    {
        return Err("已安装或安装目录已有同名文件，请核对后使用修复。".into());
    }
    if action != "install" && !installed && !managed {
        return Err("安装状态已经变化。".into());
    }
    let next = match action {
        "update" => maintenance::update(root, None)?,
        "rollback" => {
            let backup = deployment::previous(root, legacy)?;
            deployment::activate(root, &backup, legacy, true)?;
            backup
        }
        "install" | "repair" => {
            if old.as_deref().and_then(release::version) > release::version(release::CURRENT) {
                return Err("安装包早于当前版本，请使用新版安装包或执行 rollback。".into());
            }
            let package = Bundle::embedded(PAYLOAD)?;
            deployment::activate(root, &package, legacy, false)?;
            package
        }
        _ => return Err("未知安装操作。".into()),
    };
    Ok(
        json!({"previousVersion":old,"installedVersion":next.version(),"backup":folder.join(deployment::BACKUP).is_file()}),
    )
}

fn run() -> Result<()> {
    if PAYLOAD.is_empty() {
        return Err("缺少交付资源，请使用 package.ps1 生成安装程序。".into());
    }
    let root = location()?;
    let folder = root.join(".local");
    let dir = folder.join("resident");
    let installed = dir.join("port").is_file() || folder.join("installed").is_file();
    let prompt=MessageDialog::new().set_title("Codex Theme").set_description(format!(
        "安装位置  {}\n\n安装将添加当前用户登录启动项，备份并调整已有的 ChatGPT 或 Codex 官方快捷方式，不新增应用图标。启用联动会开启本机调试端口，其他本机程序也可能访问。仅在可信电脑上使用。不会重启当前客户端。\n\n卸载将还原入口并保留个人主题。",root.display()));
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

    let command = match action.as_str() {
        "安装" => "install",
        "更新或修复" if folder.join(deployment::BACKUP).is_file() => {
            let choice=MessageDialog::new().set_title("Codex Theme · 版本维护")
                .set_description("可安装当前安装包，或回退到上次更新前的程序和资源。两种操作都会保留当前个人主题与配置。")
                .set_buttons(MessageButtons::YesNoCancelCustom("使用安装包".into(),"回退上一版".into(),"取消".into())).show();
            match choice {
                MessageDialogResult::Custom(v) if v == "使用安装包" => "repair",
                MessageDialogResult::Custom(v) if v == "回退上一版" => "rollback",
                _ => return Ok(()),
            }
        }
        "更新或修复" => "repair",
        "卸载" => "uninstall",
        _ => return Ok(()),
    };
    execute(&root, command)?;
    if command == "rollback" {
        message("已回退到上一版，个人主题和配置已保留。");
        return Ok(());
    }
    if command == "uninstall" {
        message("已还原登录启动项和快捷方式。保留的用户主题可在重新安装后使用。");
        return Ok(());
    }
    let choice = MessageDialog::new().set_title("Codex Theme · 原版图标")
        .set_description("要从开始菜单的原版 ChatGPT 图标启动主题吗？开启后，服务会在识别到系统外壳刚启动的无参数客户端时，结束尚未显示窗口的新进程，带本机调试参数重新启动一次。已有会话保持原样。")
        .set_buttons(MessageButtons::YesNoCancelCustom("开启".into(), "关闭".into(), "保持原设置".into())).show();
    if let MessageDialogResult::Custom(v) = choice
        && matches!(v.as_str(), "开启" | "关闭")
    {
        maintenance::set(&dir, "start-menu", v == "开启")?;
    }
    message(
        "Codex Theme 已启用。若当前窗口未连接，请在方便时完全退出 ChatGPT（含托盘），再从已启用联动的入口打开。前往设置 → 外观 → Codex Theme 导入主题。",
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
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() {
        if let Err(err) = run() {
            message(&err);
            std::process::exit(1)
        }
        return;
    }
    maintenance::console();
    let json = args.last().is_some_and(|s| s == "--json");
    let command = args[0].to_str().unwrap_or("");
    let (name, result) = if args.len() == 1 + usize::from(json)
        && matches!(
            command,
            "install" | "repair" | "update" | "rollback" | "uninstall"
        ) {
        (command, location().and_then(|root| execute(&root, command)))
    } else {
        (
            "usage",
            Err("用法  CodexTheme-Setup install|repair|update|rollback|uninstall [--json]".into()),
        )
    };
    std::process::exit(maintenance::report(name, result, json));
}

// 对实际交付的安装器运行正式解包逻辑，命令测试只在临时目录使用副本。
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
    let bundle = Bundle::embedded(&image[start..end]).unwrap();
    assert!(bundle.file(SERVICE).unwrap() == fs::read(release.join(SERVICE)).unwrap());
    for name in FILES.iter().filter(|n| n.starts_with("assets/")) {
        assert!(bundle.file(name).unwrap() == fs::read(root.join(name)).unwrap());
    }
    let cli = temp.path().join(SERVICE);
    let installer = temp.path().join("setup.exe");
    fs::write(&installer, image).unwrap();
    fs::write(&cli, bundle.file(SERVICE).unwrap()).unwrap();
    let local = temp.path().join(".local");
    let resident = local.join("resident");
    fs::create_dir_all(&resident).unwrap();
    for name in ["port", "enabled"] {
        fs::write(resident.join(name), b"44000").unwrap()
    }
    fs::write(local.join("installed"), b"1").unwrap();
    fs::write(local.join("version"), release::CURRENT).unwrap();
    fs::write(resident.join("choice"), b"personal").unwrap();
    let call = |program: &Path, args: &[&str], code: i32| {
        let result = std::process::Command::new(program)
            .current_dir(temp.path())
            .env("LOCALAPPDATA", temp.path())
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(code));
        let data: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(data["ok"], code == 0);
        data
    };
    assert_eq!(
        call(&cli, &["status"], 0)["installedVersion"],
        release::CURRENT
    );
    assert_eq!(call(&cli, &["safe-mode", "on"], 0)["safeMode"], true);
    assert_eq!(call(&cli, &["safe-mode", "off"], 0)["safeMode"], false);
    call(&cli, &["safe-mode", "maybe"], 2);
    assert_eq!(call(&cli, &["status"], 0)["startMenu"], false);
    assert_eq!(call(&cli, &["start-menu", "on"], 0)["startMenu"], true);
    call(&cli, &["start-menu", "maybe"], 2);
    assert_eq!(call(&cli, &["start-menu", "off"], 0)["startMenu"], false);
    call(&installer, &["invalid"], 2);
    assert!(
        call(&installer, &["rollback"], 1)["error"]
            .as_str()
            .unwrap()
            .contains("备份")
    );
    if release::REPOSITORY.is_empty() {
        call(&cli, &["check-update"], 1);
        call(&installer, &["update"], 1);
        call(&cli, &["auto-check", "on"], 1);
    } else {
        assert_eq!(call(&cli, &["auto-check", "on"], 0)["autoCheck"], true);
    }
    assert_eq!(call(&cli, &["auto-check", "off"], 0)["autoCheck"], false);
    assert_eq!(fs::read(resident.join("choice")).unwrap(), b"personal");
    assert_eq!(fs::read(resident.join("enabled")).unwrap(), b"44000");
    let dir = temp.path().to_path_buf();
    temp.close().unwrap();
    assert!(!dir.exists());
}
