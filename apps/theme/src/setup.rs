#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use codex_theme::gui;
#[cfg(test)]
use codex_theme::{
    deployment::{Bundle, FILES},
    links::SERVICE,
    release,
};
use codex_theme::{
    installer::{self, Action},
    maintenance,
};
#[cfg(test)]
use serde_json::Value;
use std::env;
#[cfg(test)]
use std::{fs, path::Path};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));

#[cfg(test)]
#[path = "tests/desktop.rs"]
mod desktop;

fn main() {
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() {
        gui::open(installer::location(), Some(PAYLOAD), None);
        return;
    }
    maintenance::console();
    let json = args.last().is_some_and(|s| s == "--json");
    if json {
        args.pop();
    }
    let Some(action) = Action::parse(&args, true) else {
        std::process::exit(maintenance::report("usage",Err("用法  CodexTheme-Setup install [--full | --service-only] | repair | update | rollback | uninstall [--json]".into()),json));
    };
    let name = args[0].to_string_lossy();
    let result =
        installer::location().and_then(|root| installer::execute(&root, action, Some(PAYLOAD)));
    std::process::exit(maintenance::report(&name, result, json));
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
    use codex_theme::deployment::{CLI, MANAGER};
    assert!(bundle.file(MANAGER).unwrap() == fs::read(release.join(MANAGER)).unwrap());
    assert!(bundle.file(CLI).unwrap() == fs::read(release.join("codex-theme.exe")).unwrap());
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
        // 安装包会优先于环境变量查找注册表中的现有安装。只在同目录标记齐全时调用。
        if program == installer {
            assert!(cli.is_file() && resident.join("port").is_file());
        }
        let result = std::process::Command::new(program)
            .current_dir(temp.path())
            .env("LOCALAPPDATA", temp.path())
            .env("USERPROFILE", temp.path())
            .env("CODEX_HOME", temp.path().join(".codex"))
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(code),
            "{args:?} {}",
            String::from_utf8_lossy(&result.stdout)
        );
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
    call(&installer, &["install", "--full", "--service-only"], 2);
    call(&installer, &["install", "--service-only"], 1);
    call(&installer, &["uninstall", "--full"], 2);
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
    // 仅在独立临时目录模拟已完成迁移的仅服务安装。没有 PATH、快捷方式和登录项。
    fs::create_dir(temp.path().join("bin")).unwrap();
    let tool = temp.path().join(CLI);
    fs::write(&tool, bundle.file(CLI).unwrap()).unwrap();
    fs::write(local.join("installed"), b"service-only").unwrap();
    fs::write(resident.join("native-startup"), b"44000").unwrap();
    assert_eq!(call(&tool, &["status"], 0)["installMode"], "service-only");
    call(&tool, &["uninstall", "--full"], 2);
    call(&tool, &["uninstall"], 0);
    assert!(!tool.exists() && !cli.exists() && !local.join("installed").exists());
    assert_eq!(fs::read(resident.join("choice")).unwrap(), b"personal");
    // 卸载已移除同目录标记。用只认自身 bin 上级目录的 CLI 校验重复卸载。
    fs::write(&tool, bundle.file(CLI).unwrap()).unwrap();
    let repeated = call(&tool, &["uninstall"], 1);
    assert_eq!(repeated["error"], "未找到此目录的安装记录。");
    assert!(tool.is_file());
    assert_eq!(fs::read(resident.join("choice")).unwrap(), b"personal");
    let dir = temp.path().to_path_buf();
    temp.close().unwrap();
    assert!(!dir.exists());
}
