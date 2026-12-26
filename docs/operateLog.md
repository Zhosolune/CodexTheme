# 操作记录

## 2026-12-26 10:17 · 重构 · 独立开发、构建与交付

- 从原仓库 `afd3d0f` 拆分 `apps/theme/`、`packages/theme-core/`、`tests/` 与资源。保留 Windows 主题服务、安装器、设置面板和主题导入。以 `tests/fixtures/client.html` 取代跨项目预览页面依赖，单独验证安装器。
- 通过 `scripts/export-core.ps1` 提供经过版本控制的核心、协议、字体和许可快照。
- 拆分 `Cargo.toml`、`Cargo.lock`、`scripts/package.ps1`、`.github/workflows/windows.yml` 与开发文档，解除相邻仓库和另一产品交付物的依赖。
- 已测试。Windows x64 本地 Rust 15 项、Node 19 项、格式检查、Clippy、静默 UI 7 组和独立打包校验通过。Studio 导出与 Theme 导入、更新、重载、移除联测通过。未运行远端工作流。
