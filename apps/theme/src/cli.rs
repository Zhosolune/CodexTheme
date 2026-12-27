//! 安装在专用 bin 目录下的控制台入口。始终绑定相邻安装，不依赖调用目录。
use codex_theme::{
    Result,
    installer::{self, Action},
    maintenance,
};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};
const HELP: &str = "codex-theme status | doctor | verify | start | stop | restart | login on/off | start-menu on/off | safe-mode on/off | repair | rollback | uninstall [--json]";

fn location() -> Result<PathBuf> {
    let exe = env::current_exe().map_err(|_| "无法定位命令程序。")?;
    exe.parent()
        .filter(|p| p.ends_with("bin"))
        .and_then(Path::parent)
        .map(Path::to_owned)
        .ok_or("请使用安装目录 bin 中的命令程序。".into())
}
fn main() {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let json = args.last().is_some_and(|s| s == "--json");
    if json {
        args.pop();
    }
    let name = args.first().and_then(|s| s.to_str()).unwrap_or("");
    if !json && args.len() <= 1 && matches!(name, "" | "--help" | "-h" | "help") {
        println!(
            "Codex Theme · 服务管理\n{HELP}\n检查更新请打开 ChatGPT → 设置 → 外观 → Codex Theme。"
        );
        return;
    }
    if matches!(name, "doctor" | "verify") && args.len() == 1 {
        match location().and_then(|root| installer::diagnose(&root, name == "verify")) {
            Ok(data) => {
                if json {
                    println!("{data}");
                } else if let Some(checks) = data["checks"].as_array() {
                    for check in checks {
                        let label = match check["status"].as_str() {
                            Some("ok") => "正常",
                            Some("warn") => "提示",
                            _ => "异常",
                        };
                        println!("[{label}] {}", check["detail"].as_str().unwrap_or_default());
                    }
                }
                std::process::exit(i32::from(data["ok"] != true))
            }
            Err(e) => std::process::exit(maintenance::report(name, Err(e), json)),
        }
    }
    let result = if name == "status" && args.len() == 1 {
        location().map(|root| maintenance::status(&root))
    } else if let Some(action) = Action::parse(&args, false) {
        location().and_then(|root| installer::execute(&root, action, None))
    } else {
        std::process::exit(maintenance::report("usage", Err(HELP.into()), json))
    };
    if !json && let Ok(info) = &result {
        if name == "uninstall" {
            println!("已卸载 Codex Theme，个人主题和配置已保留。");
        } else {
            let yes = |k: &str| if info[k] == true { "开启" } else { "关闭" };
            let mode = if info["installMode"] == "full" {
                "完整安装"
            } else {
                "仅服务"
            };
            println!(
                "Codex Theme v{} · {mode}",
                info["installedVersion"].as_str().unwrap_or("未知")
            );
            if info["running"].is_boolean() {
                println!(
                    "主题服务  {}\n登录启动  {}\n原版联动  {}\n安全模式  {}",
                    if info["running"] == true {
                        "运行中"
                    } else {
                        "已停止"
                    },
                    yes("login"),
                    yes("startMenu"),
                    yes("safeMode")
                );
            }
        }
        return;
    }
    std::process::exit(maintenance::report(name, result, json))
}
