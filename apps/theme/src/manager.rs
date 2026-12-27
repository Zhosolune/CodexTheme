#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// 已安装的图形入口只管理自身目录，卸载请求仍需用户确认。
use codex_theme::gui;
fn main() {
    let root = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_owned))
        .ok_or_else(|| "无法定位安装目录。".into());
    gui::open(
        root,
        None,
        std::env::args_os()
            .nth(1)
            .and_then(|s| s.into_string().ok())
            .as_deref(),
    );
}
