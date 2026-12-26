use serde_json::json;
use std::{env, fs, path::Path};
use theme_core::{package, theme::Rules};

// 编辑器和服务独立构建。开发包只取已验证的 JSON，生成固定样式表。
fn main() {
    // 原生任务对话框需要公共控件 v6 才能显示中文按钮。
    println!("cargo:rustc-link-arg-bin=CodexTheme-Setup=/MANIFEST:EMBED");
    println!("cargo:rerun-if-changed=setup.manifest");
    println!(
        "cargo:rustc-link-arg-bin=CodexTheme-Setup=/MANIFESTINPUT:{}/setup.manifest",
        env!("CARGO_MANIFEST_DIR")
    );
    let dir = Path::new("../../themes/builtin");
    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-env-changed=THEME_PAYLOAD");
    let out = env::var_os("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let rules = Rules::new().unwrap().for_panel();
    let mut catalog = rules.catalog().unwrap();
    let items = catalog.as_array_mut().unwrap();
    items.insert(0, json!({"id":"native","name":"原版","css":""}));
    for raw in package::developers(dir, &rules).unwrap() {
        let mut item = rules.entry(&raw).unwrap();
        item["id"] = raw["id"].clone();
        item["family"] = raw["family"].clone();
        items.push(item);
    }
    fs::write(out.join("builtins.json"), catalog.to_string()).unwrap();
    let payload = env::var_os("THEME_PAYLOAD")
        .map(|path| {
            println!("cargo:rerun-if-changed={}", Path::new(&path).display());
            fs::read(path).unwrap()
        })
        .unwrap_or_default();
    fs::write(out.join("payload.zip"), payload).unwrap();
}
