//! Codex Theme 使用的 Windows 集成，独立于编辑器和 WebView。
pub mod changes;
pub mod deployment;
mod https;
pub mod links;
mod login;
pub mod maintenance;
pub mod registration;
pub mod release;
pub mod target;
pub mod windows;
use theme_core::storage;
pub type Result<T> = theme_core::Result<T>;
