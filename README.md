# Codex Theme

为 Windows Microsoft Store 版 ChatGPT 中的 Codex 桌面界面提供主题和外观设置。安装包为 `CodexTheme-Setup-x64.exe`。本项目是第三方工具，客户端更新后可能需要重新适配。运行时只需安装本产品。

## 使用 Codex Theme

1. 在可信电脑上运行安装程序。默认安装在 `%LOCALAPPDATA%\Programs\CodexTheme`。服务通过当前用户注册表 Run 登录启动，不改写官方安装文件，不接管图标或快捷方式。联动会开启本机回环调试端口，同机其他程序可能访问该端口。
2. 新安装和首次迁移默认开启原版联动。服务会尝试在窗口出现前结束刚启动的无参数 ChatGPT，带联动参数重开一次。已有窗口保持原样。若当前普通窗口没有连接，请在方便时完全退出客户端（含托盘），再点原版图标。
3. 打开 **设置 → 外观 → Codex Theme**，使用五个快捷图标或按系列和明暗浏览。选择即时生效。界面、正文、代码字体按主题保存。启用期间，下方官方主题、配色和字体选项会锁定。点击「切至 ChatGPT 基础主题」即可编辑官方设置，点击「启用 Codex Theme」可恢复上次使用的主题与字体。
4. 选择 **导入主题**，打开可信的 `.cdtheme`，查看作者、版本和许可，确认后应用。同一主题标识再次导入会提示更新。展开「我的主题」可切换和移除个人主题。删除正在使用的主题会切回官方主题，原始导出文件不受影响。
5. 再次运行安装程序可更新、修复或卸载。卸载移除本安装的登录项，保留个人主题和配置。完全退出客户端可关闭本次启动的调试端口。

服务在程序同级的 `.local/resident/choice` 记录选择，在 `.local/resident/themes/` 保存最多 64 套个人主题。兼容旧版编号。旧版已启用常驻时，将安装程序放在原 CodexThemeService.exe 旁运行以就地维护。旧版目录中的其他程序和资源仍保留。原工作室的个人主题库只由 Studio 使用。

### 主题没有生效时

在 PowerShell 中进入安装目录运行以下命令。开发目录就地部署时，将第一行改成进入服务程序所在的目录。诊断需要使用新版服务程序。

```powershell
Set-Location "$env:LOCALAPPDATA\Programs\CodexTheme"
.\CodexThemeService.exe doctor | Out-Host
.\CodexThemeService.exe verify | Out-Host
```

- `doctor` 检查启用记录、常驻锁、随包字体、商店客户端、注册表登录项、旧入口迁移状态及进程端口归属。未打开客户端时仅提示等待。任务栏固定项若含旧参数，请从原版图标重新固定。
- `verify` 还会检查所有匹配的应用窗口是否加载本轮服务的面板和样式，并读取实际生效的 CSS。主动切回官方基础主题也算验证通过。没有匹配窗口、窗口尚未同步或样式失效时返回异常。等主窗口加载和切换完成后再试。
- 两个命令均可追加 `--json`，例如 `.\CodexThemeService.exe verify --json | ConvertFrom-Json`。结果包含 `ok` 和 `checks`，通过窗口验证后还包含 `windows` 及 `mode`（`theme` 或 `native`）。退出码 `0` 表示通过或仅有提示，`1` 表示检查异常，`2` 表示参数错误。报告不输出个人路径、对话、端口或主题名。诊断不会启动、重启客户端或重新注入样式。

### 原版启动联动

当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 下只登记 `CodexThemeService`，命令为带引号的服务绝对路径。安装器不会覆盖同名的其他命令。若登录时 ChatGPT 先于服务运行，请等服务就绪后完全退出客户端再打开。服务不会接管已经运行的普通实例。

服务在读取主题库前建立进程基线。独立线程在启动后前 30 秒每约 15 毫秒采样，之后每约 30 毫秒采样。枚举失败时保留最近的完整结果。新进程信息暂时不可用时，在 150 毫秒内重试读取。只处理本会话内资源管理器、开始菜单或受支持的 Windows 搜索宿主刚启动的无参数主程序。协议、自定义参数、已有主实例、可见窗口、渲染或其他工作进程都会使接管跳过。

须在创建后 500 毫秒内发现进程，随后在 400 毫秒内完成核验。服务通过商店包族专属的 `chatgpt-desktop.exe` 别名挂起创建候选进程，检查商店版本、包身份、路径、应用标识和启动参数，再复核原进程。核验失败时保留普通启动。通过时结束刚启动的进程，再恢复候选进程，可能短暂闪动。10 秒内最多自动重开 3 次，重开错误后暂停 10 秒。

ChatGPT 自动分配本机调试端口。服务核对包身份及安装标识后，从 Windows 监听表查找主进程唯一的 `127.0.0.1` 端口，归属不明确时暂停连接。若未生效，运行 `doctor` 查看最近一次冷启动判定和耗时，重开后用 `verify` 检查实际样式。

可在服务目录执行 `.\CodexThemeService.exe start-menu off --json` 关闭联动，改为 `on` 恢复。关闭后普通冷启动不加载主题，已经连接的窗口不受影响。新版修复保留此选择。

### 升级旧版

v0.4.0 起不再创建、接管或定时修复客户端快捷方式，也不生成图标。升级时按旧备份还原桌面、开始菜单及 OpenAI 分组中的入口，兼容固定和动态端口，旧商店路径失效时尝试恢复为系统的官方应用项。仅移除内容仍匹配的旧专用入口和属于本安装的登录链接。已删除的入口不会补建，用户修改过的入口、只读文件和无法确认归属的备份会保留，`doctor` 会提示核对。旧图标缓存可能仍被其他入口引用，保留原文件。

旧版在线更新程序可能在交接时再次写入入口，新服务等更新器释放安装锁后补做迁移。若需避免旧程序再次写入，请使用新版完整安装器升级。正在运行的旧端口连接保留至完全退出客户端。

### 更新、回退与安全模式

- **离线更新**。运行新版本安装器，选择「更新或修复」。默认不联网。未指定 GitHub 发布仓库的构建会在外观面板明确显示离线提示。
- **在线更新**。已配置仓库时，打开外观面板，点击「检查更新」查看当前版本、最新正式版与纯文本更新说明。勾选「自动检查」后，服务会在启动后及持续运行期间每 24 小时查询一次。取消后停止后续调度，正在进行的请求可正常结束。只有点击「立即更新」或执行更新命令才下载。更新优先复用已校验的字体，仅重启主题服务。官方客户端保持运行。
- **回退**。更新前在 `.local/previous.zip.sha256` 保存一份带摘要的程序和资源备份。再次运行安装器，选择「更新或修复 → 回退上一版」，或执行安装器的 `rollback --json`。回退成功后消耗这份备份。同一服务程序的修复保留已有备份。残缺安装请使用完整安装包修复。旧开发目录仅备份和替换服务，不支持在线更新。
- **安全模式**。点击「进入安全模式」暂停个人主题、自定义样式、字体与宽度覆盖，解锁官方设置。模式保持到手动退出。面板无法使用时，在服务目录执行 `.\CodexThemeService.exe safe-mode on --json | Out-Host`，将 `on` 改为 `off` 恢复。安全模式与平时切换基础主题独立，退出后使用原有配置。
- **宿主兼容性**。诊断和面板会标明 Store 客户端版本。未知版本允许试用，建议执行 `verify`。明确不兼容时暂停注入、安装和自动重开，可运行诊断或卸载。遇到不适配时使用修复了兼容性的完整安装包。

新服务启动时校验常驻锁、新会话标记和目标版本，有受管窗口时检查实际面板及 CSS。未启动客户端或普通启动未联动时只验服务。安装或更新失败后逆序还原文件、登录项和迁移中的旧入口，并按原运行状态尝试恢复旧服务。遇到文件被外部占用或改动时会报告恢复不完整。备份不含个人主题及选择。断电、强制结束进程不在自动恢复范围内，请用完整安装器修复。

详细命令、JSON 字段和处理顺序见 [AI Agent 安装与排障指南](docs/Agent维护.md)。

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

## 文件图标

回答中的本地文件引用与变更列表共用 [Symbols](https://github.com/miguelsolorio/vscode-symbols) 0.0.21。完整文件名优先于复合后缀和普通扩展名。图标固定占位 16px，按原图比例显示，保留客户端的点击和复制行为。资源内置，离线可用，见[主题来源及许可](docs/主题许可.txt)。

开发者更新快照时运行 `node scripts/import-symbols.mjs <Symbols扩展目录>`，核对版本、映射和 MIT 许可后运行排版及服务测试。共享核心保留上游的文件和目录图标定义，当前界面仅装饰文件。常规构建无需上游目录。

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
cargo test --locked -p codex-theme verify_delivery -- --ignored
```

x64 产物位于 `dist/CodexTheme-Setup-x64.exe`。Windows arm64 在对应的 MSVC 主机上构建。请分发脚本生成的安装器，单独构建安装器二进制会缺少内嵌资源。每个仓库有独立的 Cargo.lock 和 Windows 手动构建工作流。GitHub Actions 生成可下载的产物，发布时选用本仓库的产物，不自动创建 Release。

#### 发布在线更新

当前仓库没有绑定发布地址。发行方在 [release.rs](apps/theme/src/release.rs) 固定 `REPOSITORY` 为受控的 `owner/repo`，维护 `OBSERVED`、`BLOCKED` 两份精确的 Store 四段版本列表，提前在构建中启用。前者只表示有适配样本。发布前核对工作区 Cargo 版本，创建对应的正式版标签 `vX.Y.Z`。配置变动需要重新构建，首次接入须安装该构建。

| x64 交付物 | 用途 |
| --- | --- |
| `CodexTheme-Setup-x64.exe` | 完整离线安装及 Agent 维护 |
| `CodexTheme-Update-x64.zip` | 服务、说明、许可和覆盖全部文件的 SHA-256 清单 |
| `CodexTheme-Fonts-x64.zip` | 清单与本机字体或其许可不匹配时按需下载 |

将三份同一构建的文件原名上传至同一草稿，确认无误再发布为不可变正式 Release。arm64 相应替换文件名后缀。工作流只生成构建产物。在线检查读 [GitHub 最新正式版](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)，按固定仓库和数字资产 ID [下载发行附件](https://docs.github.com/en/rest/releases/assets#get-a-release-asset)。只接受系统证书验证通过的 HTTPS 和一次指向 GitHub 发行文件域的跳转。默认要求不可变发布、架构文件名、唯一资产、长度和 GitHub SHA-256 摘要，解包后再核对版本、架构、白名单和文件摘要。发布权限和 GitHub API 是信任边界，摘要校验不提供独立的作者签名。不要将仓库交给不可信的发布者。

工程参考了船板 [install.mjs](https://github.com/Anarcadia/chuanban-antigravity-theme-patch/blob/main/install.mjs) 的升级锁、程序与个人数据分离、验活及回退流程。运行时使用本项目的原生程序，更新不执行远程脚本。

开发时优先运行[静默分组测试](docs/testing.md)，发布前执行完整回归。跨版本兼容性测试只需交换[主题包](docs/主题包.md)。

## 共享核心

本仓库维护 `packages/theme-core/` 中的 Rust 校验器与 JavaScript 渲染核心。内置配色、字体和许可在此维护。新增设置可直接修改 `apps/theme/src/panel.mjs` 与 `service.rs`，无需工作室。

核心变更提交后运行 `./scripts/export-core.ps1`，将已提交的核心源码、字体、许可和协议导出到 `dist/CodexTheme-Core-*.zip`。Studio 按需固定该快照。产品设置、个人配置与 `themes/builtin/` 中的本仓库扩展不会被带入。
