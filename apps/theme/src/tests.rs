use super::*;
mod dynamic_port;
mod history;
use serde_json::json;
use std::{env, fs, net::TcpListener, path::PathBuf, process};
// 测试窗口和主题文件分别隔离，不复用本机用户配置。
pub fn folder() -> PathBuf {
    let path = PathBuf::from(env::var_os("STUDIO_TEST_DIR").expect("需要测试目录"));
    assert!(path.is_absolute() && path.is_dir());
    path
}

#[test]
fn verified_font_chunks() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for id in ["google", "googleCode", "inter", "sarasa", "slab"] {
        let raw = theme_core::font_bytes(&root, id).unwrap();
        let mut rebuilt = Vec::new();
        for chunk in raw.chunks(256 * 1024) {
            rebuilt.extend(STANDARD.decode(STANDARD.encode(chunk)).unwrap());
        }
        assert_eq!(raw.len(), rebuilt.len());
        assert!(raw == rebuilt);
        assert!(theme_core::font_data(&root, id).unwrap() == STANDARD.encode(&raw));
    }
    let dir = tempfile::tempdir().unwrap();
    let fonts = dir.path().join("assets/fonts");
    fs::create_dir_all(&fonts).unwrap();
    let mut bytes = theme_core::font_bytes(&root, "googleCode").unwrap();
    bytes[0] ^= 1;
    fs::write(fonts.join("GoogleSansCode.ttf"), bytes).unwrap();
    assert!(!theme_core::check_font(dir.path(), "googleCode"));
    assert!(!theme_core::check_font(&root, "../googleCode"));
    dir.close().unwrap();
}

#[test]
fn target_filter() {
    let target = json!({"type":"page","id":"Abc_-12","url":"app://-/index.html"});
    assert!(cdp::target_allowed(&target));
    for (key, value) in [
        ("type", "webview"),
        ("type", "iframe"),
        ("url", "https://example.invalid"),
        ("url", "app://other/index.html"),
        ("url", "app://-/index.html.ext"),
        ("url", "app://-/other.html"),
        ("id", ""),
        ("id", "../x"),
    ] {
        let mut rejected = target.clone();
        rejected[key] = json!(value);
        assert!(!cdp::target_allowed(&rejected));
    }
    let mut valid = target;
    valid["url"] = json!("app://-/index.html?window=2#/thread");
    assert!(cdp::target_allowed(&valid));
}

#[test]
fn loopback_only() {
    // 真实套接字只绑定回环地址，对外监听由 windows 模块用模拟表项验证。
    let local = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = local.local_addr().unwrap().port();
    assert!(windows::owns_port(port, process::id()).unwrap());
    assert!(!windows::owns_port(port, 0).unwrap());
    drop(local);
    assert!(!windows::owns_port(port, process::id()).unwrap());
}

#[test]
#[ignore = "只在获准的已登录独立开发窗口检查外观设置"]
fn dev_settings() -> Result<()> {
    let client = windows::existing(&windows::locate()?.exe, target::Target::Independent)?
        .ok_or("独立窗口未运行")?;
    let ids = cdp::targets(&client, None)?;
    if ids.len() != 1 {
        return Err(format!("独立应用窗口数量 {}，停止检查", ids.len()));
    }
    crate::service::check_panel(&client, &ids)
}

#[test]
#[ignore = "仅由隔离 Edge 服务组执行，不连接日常客户端"]
fn verify_host() {
    let pid = env::var("STUDIO_EDGE_PID").unwrap().parse().unwrap();
    let port = env::var("STUDIO_EDGE_PORT").unwrap().parse().unwrap();
    let client = windows::Instance::attach(pid, port).unwrap();
    let dir = folder().join(".local/resident");
    assert!(codex_theme::registration::service_running(&dir));
    assert!(diagnostics::probe(&client, &dir, 0).is_err());
    let result = diagnostics::probe(&client, &dir, port);
    let expected = env::var("STUDIO_VERIFY_MODE").unwrap();
    if expected == "disabled" {
        assert!(result.unwrap_err().contains("缺少本轮面板"));
    } else if expected == "mixed" {
        assert!(result.unwrap_err().contains("多个窗口的外观尚未同步"));
    } else {
        let count = env::var("STUDIO_VERIFY_WINDOWS")
            .map(|n| n.parse::<usize>().unwrap())
            .unwrap_or(1);
        assert_eq!(result.unwrap(), (count, expected.as_str()));
    }
}

#[test]
#[ignore = "仅由独立 Edge 界面测试驱动"]
fn service_host() {
    if env::var_os("THEME_TEST_SAMPLE").is_some() {
        // 只响应本轮测试父进程的取样请求，不引入计时器或额外的周期唤醒。
        std::thread::spawn(|| {
            let mut history = history::Trial::default();
            for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
                if line == "sample" {
                    eprintln!("THEME_SAMPLE {}", cdp::sample::snapshot());
                } else if let Some(request) = line.strip_prefix("history ") {
                    history.reply(request);
                }
            }
        });
    }
    let pid = env::var("STUDIO_EDGE_PID").unwrap().parse::<u32>().unwrap();
    let port = env::var("STUDIO_EDGE_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let client = windows::Instance::attach(pid, port).unwrap();
    assert!(cdp::targets(&client, None).unwrap().is_empty());
    let root = folder();
    // 单跑导入用例也使用真实打包器。完整回归必须读取工作室实际导出的文件。
    if env::var("STUDIO_TEST_PACKAGE").as_deref() == Ok("1") {
        let file = root.join("Codex - 星夜.cdtheme");
        assert!(!file.exists());
        let mut input = json!({
            "name":"星夜", "partial":true, "colors":{"accent":"#ab3366"}, "css":"",
            "meta":{"id":"starry-night","version":"1.0.0","description":"隔离导入测试","author":"测试","license":"MIT"},
            "typography":{"ui":"google","body":"inter","code":"slab"},
            "layout":{"lineHeight":1.74}
        });
        let rules = theme_core::theme::Rules::new().unwrap();
        fs::write(
            file,
            theme_core::package::pack(&rules, &input, false).unwrap(),
        )
        .unwrap();
        // 同时确认两份不同标识的主题，防止同名更新掩盖另一个窗口的丢单。
        let other = root.join("Codex - 晨雾.cdtheme");
        assert!(!other.exists());
        input["name"] = json!("晨雾");
        input["meta"]["id"] = json!("morning-mist");
        input["colors"]["accent"] = json!("#398899");
        fs::write(
            other,
            theme_core::package::pack(&rules, &input, false).unwrap(),
        )
        .unwrap();
    }
    let home = root.join(".local");
    let dir = home.join("resident");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("enabled"), port.to_string()).unwrap();
    crate::service::run(&home).unwrap();
}
