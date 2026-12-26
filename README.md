# Codex Theme

为 Windows Microsoft Store 版 ChatGPT 中的 Codex 桌面界面提供主题和外观设置。安装包为 `CodexTheme-Setup-x64.exe`。本项目是第三方工具，客户端更新后可能需要重新适配。运行时只需安装本产品。

## 使用 Codex Theme

1. 在可信电脑上运行安装程序。新安装默认位于 `%LOCALAPPDATA%\Programs\CodexTheme`。程序会向当前用户添加登录启动项，备份并更新支持的桌面、开始菜单 ChatGPT 快捷方式。通过这些入口启动会开启本机回环调试端口，同机其他程序可能访问该端口。服务不改写官方安装文件。
2. 当前会话不会被自动关闭。若原普通窗口没有连接，在方便时彻底退出客户端（含托盘），从配置好的入口重新打开。任务栏固定入口可能仍沿用旧参数。
3. 打开 **设置 → 外观 → Codex Theme**，使用五个快捷图标或按系列和明暗浏览。选择即时生效。界面、正文、代码字体按主题保存。启用期间，下方官方主题、配色和字体选项会锁定。点击「切至 ChatGPT 基础主题」即可编辑官方设置，点击「启用 Codex Theme」可恢复上次使用的主题与字体。
4. 选择 **导入主题**，打开可信的 `.cdtheme`，查看作者、版本和许可，确认后应用。同一主题标识再次导入会提示更新。展开「我的主题」可切换和移除个人主题。删除正在使用的主题会切回官方主题，原始导出文件不受影响。
5. 再次运行安装程序可更新或卸载。卸载会还原受管入口和登录启动项，保留个人配置。完全退出当前客户端可关闭本次启动的调试端口。

服务在程序同级的 `.local/resident/choice` 记录选择，在 `.local/resident/themes/` 保存最多 64 套个人主题。兼容旧版编号。旧版已启用常驻时，将安装程序放在原 CodexThemeService.exe 旁运行以就地维护。旧版目录中的其他程序和资源仍保留。原工作室的个人主题库只由 Studio 使用。

### 对话区宽度

启用 Codex Theme 后，在 **设置 → 外观 → Codex Theme → 对话区宽度** 选择布局。回答、表格、代码块和输入框会同步调整。

| 模式 | 效果 |
| --- | --- |
| 窄 | 正文最宽 640 px |
| 默认 | 沿用客户端原有布局，保留宽表格的原生扩展方式 |
| 宽 | 正文最宽 960 px |
| 填充 | 预留左侧目录条、滚动条和两侧内边距，利用剩余宽度 |

窗口变窄或打开侧栏时，对话区自动收窄。超宽表格和长代码可在各自区域内横向滚动。宽度由本机各套主题共用，切回官方基础主题时暂停应用，重新启用后恢复。宽度不随主题包导出，也不修改资料空间的「页面全宽显示」。

旧版「加宽」「全宽」分别转为「宽」「填充」。原自定义宽度就近匹配窄、默认或宽，按 640、736、960 px 计算，距离相同时选默认。

随包包含更纱黑体 UI、等距更纱 Slab、Google Sans Flex、Google Sans Code 和 Inter，优先调用本机字体，缺少时校验并按需加载随包文件。Anthropic Serif 和 Mono 仅在本机可用时调用。无需安装系统字体。见[字体来源及许可](assets/fonts/OFL.txt)。

草墨石砚默认用 Google Sans Flex 排西文和数字，中文回退至更纱黑体 UI。界面字宽轴为 92，正文为 100，普通段落字重为 400。输入框单独使用等距更纱 Slab。选择其他正文字体时，输入框仍保持等距。已有自选字体会保留，点击「恢复默认字体」只重置当前主题的三项选择。

## 内置主题

| 系列 | 主题 |
| --- | --- |
| 工作室 | 夜航、薄荷、暮紫、纸白 |
| [船板](https://github.com/Anarcadia/chuanban-antigravity-theme-patch) | 莫兰迪矿灰、Absolutely!、素绢浅雾、敦煌古壁、草墨石砚、深海石青、暖纸深色、幽林深色 |
| [Catppuccin](https://github.com/catppuccin/palette) | Latte、Frappé、Macchiato、Mocha |
| [Rosé Pine](https://github.com/rose-pine/neovim) | Rosé Pine、Moon、Dawn |
| [Tokyo Night](https://github.com/folke/tokyonight.nvim) | Tokyo Night、Storm、Moon、Day |

配色取自各项目源码，按客户端界面分区适配。部分面板文字为保证对比度做了调整。保留客户端布局，不含上游壁纸或程序。详见[配色来源和许可](docs/主题许可.txt)。

## 独立构建和发布

在仓库根目录准备 Windows MSVC、Rust 1.92 或以上、C++ 生成工具、Windows SDK、PowerShell 7 和 Node.js 24 或以上。首次获取依赖后可设置 `$env:CARGO_NET_OFFLINE="true"` 离线构建。

```powershell
cargo fetch --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
node --test tests/core.test.mjs
node tests/ui.mjs
./scripts/package.ps1
cargo test --locked -p codex-theme --bin CodexTheme-Setup verify_delivery -- --ignored
```

x64 产物位于 `dist/CodexTheme-Setup-x64.exe`。Windows arm64 在对应的 MSVC 主机上构建。请分发脚本生成的安装器，单独构建安装器二进制会缺少内嵌资源。每个仓库有独立的 Cargo.lock 和 Windows 手动构建工作流。GitHub Actions 生成可下载的产物，发布时选用本仓库的产物，不自动创建 Release。

开发时优先运行[静默分组测试](docs/testing.md)，发布前执行完整回归。跨版本兼容性测试只需交换[主题包](docs/主题包.md)。

## 共享核心

本仓库维护 `packages/theme-core/` 中的 Rust 校验器与 JavaScript 渲染核心。内置配色、字体和许可在此维护。新增设置可直接修改 `apps/theme/src/panel.mjs` 与 `service.rs`，无需工作室。

核心变更提交后运行 `./scripts/export-core.ps1`，将已提交的核心源码、字体、许可和协议导出到 `dist/CodexTheme-Core-*.zip`。Studio 按需固定该快照。产品设置、个人配置与 `themes/builtin/` 中的本仓库扩展不会被带入。
