#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// 主题服务独立运行。内置主题在编译期生成，导入时使用共享校验器。
mod catalog;
pub mod cdp;
mod diagnostics;
use codex_theme::{links, target, windows};
pub mod service;
use theme_core::storage;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, String>;

fn main() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else { return };
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !args.is_empty() {
        std::process::exit(diagnostics::command(dir, &args));
    }
    if service::run(&dir.join(".local")).is_err() {
        std::process::exit(1);
    }
}
