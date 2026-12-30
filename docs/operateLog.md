## 2026-12-30 16:47 · 修改 · v0.14.1 放大首页服务状态并区分连接情况

- `apps/theme/src/gui/view.rs` 将首页状态区从 104 增至 144 个逻辑像素，用对勾、时钟、警示、停止和刷新图形配合服务标题与连接文字。操作结果移到按钮下方，保留版本、检查更新与立即更新入口。窗口仍为 624 × 416。同步预览、README 与测试指南。
- `gui/win32/tests.rs` 验证服务与连接状态组合、旧连接记录、重启提示和四档缩放的图形像素。首轮预览发现等待图标显示为空框，改用图形绘制时钟并检查指针。格式、Clippy、Rust 常规 95 项、Node 核心 26 项、无头 UI 8 组、隔离桌面测试与交付验证 3 项均通过。预览使用模拟数据，未操作日常客户端。
- 旧版三份交付文件按哈希校验备份到 `dist/v0.14.0/`。本地 x64 安装程序和更新清单的版本均为 0.14.1。

## 2026-12-30 16:36 · 重构 · v0.14.0 首页显示服务状态并直接更新

- `apps/theme/src/gui/` 首页并排展示已安装服务、当前安装包或管理器、最新正式版，保留连接状态与启停操作。发现新版时突出目标与来源，支持首页检查、确认在线更新或使用当前安装包离线升级。四个开关移到「服务设置」，兼容 `--settings`，调整开关后留在原页。同步分类帮助、README、安装说明和预览。
- `release.rs`、`controls.rs` 和 `installer.rs` 通过安装目录的 `.local/resident/latest-release.json` 共享版本、校验标识及检查时间，卸载时清理。沿用自动检查开关，超过 24 小时的结果单独标记。在线更新在持锁后重新核对已确认的版本与摘要，复用原有安装事务。
- 已测试。四档缩放、首页版本比较、自动检查调度、缓存损坏、设置页与更新确认路径通过。沙箱临时卷的原子重命名返回 Windows 错误 650，在普通临时目录单测和全量回归均通过。预览发现更新区次要按钮有灰底，修复面板背景继承后重新验证。格式、Clippy、Rust 常规 94 项、Node 核心 26 项、无头 UI 8 组通过。
- 隔离桌面验证新版安装包识别旧版、进入确认并取消后版本不变，以及设置操作入口、服务启停和诊断。交付验证 3 项通过。在线检查使用模拟数据，未连接真实发布源或升级日常安装。旧版三份文件已校验备份到 `dist/v0.13.0/`，新安装程序和更新清单版本均为 0.14.0。

## 2026-12-30 15:55 · 新增 · v0.13.0 版本查询、分类帮助与诊断历史

- `apps/theme/src/gui/` 在首页显示已安装服务版本，「关于软件」区分本机服务、安装包或管理器与最新正式版。手动查询复用固定的 GitHub 发布源，允许查询期间返回。帮助拆为六类，长文保留可选择的原生文本框，按实际换行绘制可拖动的细滚动条。
- `gui/reports.rs` 为管理窗口的诊断报告加上本机时间，在安装目录 `.local/diagnostics.db` 按事务保存最近 20 份脱敏报告。跨窗口可翻阅和复制。保存失败仍显示当次报告。安装前检查、命令行诊断不写历史。
- `gui/win32.rs` 修复鼠标返回后的焦点框，保留键盘焦点。安装器、管理器和 `resources.rs` 生成的图标改用 Windows 浅色配色。同步使用说明、预览、测试指南及版本记录。
- 已测试。修复前复现焦点像素差异，修复后鼠标与键盘分支通过。核对四档缩放、滚动和翻页、版本比较及离线提示、历史上限及损坏文件保护。格式、Clippy、Rust 常规 91 项、Node 核心 26 项、静默 UI 8 组通过。隔离桌面验证安装包与管理器共享诊断报告，交付验证 3 项通过。更新源使用模拟响应，未实查线上版本，未操作日常客户端。
- 已校验备份旧版三份交付文件到 `dist/v0.12.0/`。生成本地 x64 安装包、更新包和字体包，安装程序与更新清单版本均为 0.13.0。

## 2026-12-30 15:28 · 重构 · v0.12.0 合并管理窗口首页和设置

- `apps/theme/src/gui/` 将窗口收至 624 × 416 逻辑像素，移除侧栏与常驻说明。主界面直接启停服务和切换三个开关，维护页按安装状态列出修复、回退、切换模式和卸载。重排安装、确认、诊断和帮助页面，保留旧设置入口与可访问名称。同步 README、安装包说明、界面预览和测试指南。
- 根据 Windows 启动来源与参数的实际判断，将面向用户的联动名称改为「启动 ChatGPT 时自动连接」。同步诊断、命令行和运行提示，启动条件、命令与配置不变。
- 已测试。四档缩放、设置行、维护入口及确认返回路径通过。首次打包后在隔离桌面两次复现关窗返回 `0xC000000D`，调整绘图资源释放时机并重新打包，独立桌面连续两轮通过。格式、Clippy、Rust 常规 87 项、Node 核心 26 项、静默 UI 8 组及交付 3 项通过。
- 旧 x64 交付文件已按哈希核对并保存在 `dist/v0.11.7/`。生成 v0.12.0 安装包、更新包和字体包，安装包版本与更新清单一致。未改动本机安装。

## 2026-12-30 14:47 · 修改 · v0.11.9 整理管理窗口层级和服务设置交互

- `apps/theme/src/gui/view.rs` 和 `win32/smooth.rs` 将服务概览分为状态、常用操作与维护区，统一标题和操作行的间距，精简安装提示。帮助和诊断保留可复制的原生文本框。同步 README 的两张示例图。
- `apps/theme/src/gui/win32.rs` 将三个设置项改为整行按钮，保留原生名称和键盘操作。保存时禁用按钮并保留布局，焦点使用圆角轮廓。`gui/mod.rs` 统一联动确认页取消、Esc 和失败后的返回位置。
- 已测试。隐藏窗口核对设置行尺寸、名称、路由和禁用状态，内存画布检查 100%、125%、150%、200% 缩放的页面与边缘。抽查七组文字配色，对比度最低 4.79∶1。格式、Clippy、Rust 常规 86 项、Node 核心 26 项和静默 UI 8 组通过。未运行打包后的独立桌面测试，未操作日常客户端。

## 2026-12-30 14:22 · 修改 · v0.11.8 平滑安装器和管理器边缘，收敛文字字重

- `apps/theme/src/gui/win32/smooth.rs` 用 Direct2D 绘制圆角和圆点，DirectWrite 对自绘文字及图标做灰度抗锯齿。按窗口物理像素对齐控件边界，绘制失败时保留 GDI 回退。帮助和诊断的可复制文本框继续用原生控件。
- `apps/theme/src/gui/view.rs` 仅给页面主标题使用半粗体。`apps/theme/resources.rs` 补齐侧栏标志尺寸，同步 README 的安装和管理预览。
- 已测试。100% 缩放下先复现状态圆点无过渡像素，修复后圆点和主按钮左上角分别检测到 12 和 11 个过渡像素。100%、125%、150%、200% 的文字与图标彩边、形状、页面布局和隐藏按钮测试通过。格式、Clippy、Rust 常规 85 项、Node 核心 26 项、静默 UI 8 组通过。首轮 10 项 Rust 测试受沙箱权限限制，单组及全量在沙箱外复跑通过。未改动日常客户端。

## 2026-12-30 14:02 · 发布 · v0.11.7 归档任务清单和对话目录书签样式更新

- 更新 `Cargo.toml`、`Cargo.lock` 和 `docs/版本更新记录.md`，合并归档清单悬停字色、箭头旋转过渡和预览书签去光圈调整，生成 x64 安装包、更新包和字体包。
- 格式、Clippy、Rust 常规 84 项、Node 核心 26 项、静默 UI 8 组、隔离任务清单服务、管理窗口及交付检查 3 项均通过。安装包与更新清单的版本一致，三个已安装程序的哈希与构建产物一致。
- 本机从 v0.11.6 原地升级，保留安装方式、登录启动、原版联动、安全模式和自动检查设置，已生成回退备份。ChatGPT 主进程未重启。在客户端内运行 `verify` 触发父进程检查，改用只读方式确认当前对话的服务标记匹配、主题就绪、清单与书签新样式已加载。

## 2026-12-30 13:45 · 修改 · 去除对话目录预览书签的悬停效果和圆环

- `packages/theme-core/theme.mjs` 将完整主题的书签样式限定在预览标题行。图标只按收藏状态着色，键盘聚焦时用短下划线提示，保留卡片和目录刻度的原有样式。
- 已测试。`tests/frontend-ui.mjs` 先复现已收藏书签残留底色，修复后通过 23 款预设及鼠标、键盘检查。隔离 Edge 中，草墨石砚、夜航在未收藏和已收藏两种状态下，悬停、按下和松开的截图分别与初始画面一致。格式、Clippy、Rust 常规 84 项、Node 核心 26 项、静默 UI 8 组通过。

## 2026-12-30 13:29 · 修改 · 对齐归档清单与用时按钮的悬停反馈

- `apps/theme/src/service/managed/plans/card.mjs` 让归档清单悬停时只切换到正文色，保留执行中卡片的悬停底色。折叠箭头沿用客户端的旋转时长和缓动曲线，默认 150 毫秒，系统或客户端开启减少动态效果时即时切换。
- 已测试。`tests/plan-service.mjs` 先复现悬停只改变底色，修复后通过草墨石砚、夜航、无用时行、双向过渡与减少动态效果检查。隔离预览核对两个主题的旋转角度，格式、Clippy、Rust 常规 84 项、Node 核心 26 项和静默 UI 8 组均通过。

## 2026-12-30 12:36 · 修改 · v0.11.6 归档清单并入用时行，补齐对话目录配色

- `apps/theme/src/service/managed/plans/card.mjs` 在本轮主分区的用时按钮右侧放置独立的清单入口，下方只展开步骤。保留悬停、键盘操作、手动折叠选择和原生按钮焦点顺序。用时行暂缺或归属不唯一时，紧凑入口保留在首条消息下方。执行中及待确认的卡片不移动。
- `packages/theme-core/theme.mjs` 按目录和浮层各自的属性映射刻度、书签、预览标题和摘要。避免带书签的外层对话框叠色，只在完整主题的预览内补偿辅助文字对比度。同步主题包说明、安装包说明、测试指南和 README 示例图。
- 已测试。核对客户端 26.1218.14179.0 的静态组件标记，在隔离 Edge 中复现旧版夜航摘要对比度不足。修复后 `tests/frontend-ui.mjs` 的 23 款内置主题预览摘要对比度均达到 4.5:1。正式服务清单测试覆盖独立折叠、无用时回退、焦点、按钮重建、关闭及历史恢复。多窗 38 项、历史库与三窗生命周期回放通过。
- 格式、Clippy、Rust 常规 84 项、Node 核心 26 项、静默 UI 8 组、x64 打包、隔离桌面管理器和 3 项交付校验通过。示例图由隔离页面使用正式渲染器生成，未操作日常客户端或更改本机安装。

## 2026-12-30 11:55 · 修复 · v0.11.5 完整主题统一组件默认外观

- `packages/theme-core/theme.mjs` 把组件边框、圆角和交互样式从预设质感分支提到所有完整主题。文件卡片改用连续实体边框，公共几何规则降低选择器权重，保留作者的区域设置及自定义覆盖。增量主题不自动加载完整组件规则。
- `packages/theme-core/typography.mjs`、`apps/theme/src/panel.mjs` 和 `service/bridge.rs` 对齐界面、正文、输入框默认字体和字宽，保留明确的衬线正文、主题包字体以及用户自选字体。同步说明文档和版本记录。
- 已测试。`tests/core.test.mjs` 复现早期主题缺少组件规则，`tests/frontend-ui.mjs` 复现作者虚线样式被覆盖。修复后独立预览及常驻选择器均通过。`tests/service-ui.mjs` 在隔离 Edge 中切换 23 款内置主题，对照 10 类组件。格式、Clippy、Rust 常规 84 项、Node 核心 26 项、静默 UI 8 组、x64 打包、隔离桌面及 3 项交付检查通过。
- 经授权原地升级，保持 ChatGPT 原进程，在当前会话通过设置切换草墨石砚、纸白、夜航并恢复草墨石砚。三款配色的变更卡片均为 960 × 212.375 CSS 像素，左右文件行各内收 1 像素，实线 1 像素、圆角 13 像素、无内阴影。用户气泡、行内代码、代码块、表格、输入框与侧栏选中行尺寸及圆角保持一致。

## 2026-12-30 11:30 · 修复 · v0.11.4 重启服务时保持清单与旋转动画

- `apps/theme/src/installer.rs`、`registration.rs` 和 `service/managed.rs` 把显式重启与停服分开。交接请求只匹配正在退出的服务，保留本安装的归属记录并在重启初期加快连接复核。主动停服、升级和卸载按原流程清理。
- `service/managed/plans.rs`、`plans/world.mjs`、`plans/view.mjs` 复核同一文档的两个执行上下文、代次和序号。交接期间保留原卡片、动画和官方入口隐藏样式，复用有界缓存补交变化和待查记录。新服务未接管时沿用 20 秒自清期限。
- 已测试。`tests/plan-service.mjs` 修复前复现卡片丢失，修复后通过逐帧、断开期间读写、关闭开关和超时清理检查。格式、Clippy、Rust 常规 84 项、Node 核心 25 项、静默 UI 8 组、多窗口 38 项、历史恢复、服务交接、x64 打包、隔离桌面及 3 项交付检查通过。
- 经用户授权原地升级，保持 ChatGPT 原进程，在当前对话前台用已安装 CLI 重启 v0.11.4。9.5 秒采集 685 帧，原卡片和动画对象始终保留，官方入口和浮层可见 0 帧，动画时钟从 10190 ms 走到 19698 ms，最大采样间隔 176 ms。36 秒后继续旋转，第 5 步正常更新，重启请求已清除。

## 2026-12-30 11:03 · 修复 · v0.11.3 任务中途重启后的重复入口与进度动画

- `apps/theme/src/service/managed/plans/view.mjs` 会将缺少终态的历史进度恢复为待确认。此前 `card.mjs` 在此状态下既停用旋转，也撤掉隐藏官方入口的样式。用临时服务重现了主题卡停在 3/4、官方第 4/4 步和浮层同时显示。
- `apps/theme/src/service/managed/plans/card.mjs` 仅在原生当前步、总数与活动时间线的一份未决快照唯一吻合且没有后续回复行时，临时恢复执行中显示。局部监听步骤栏变化，未改动通知白名单、数据库或终态处理。不能判定时保留原生提示。同步 `README.md`、`docs/testing.md` 与版本文件。
- 已测试。`tests/plan-service.mjs` 修复前复现，修复后在同页中途重启及新页恢复均通过，核对实际旋转、减少动态效果、重复浮层、同号冲突、后续回复和中断。多窗 38 项、历史恢复、格式、Clippy、Rust 常规 84 项、Node 核心 25 项、静默 UI 8 组、x64 打包、隔离桌面和 3 项交付校验通过。原生步骤栏用隔离 Edge 夹具复现，未在日常客户端上注入或升级。

## 2026-12-30 10:52 · 修改 · v0.11.2 无托盘后台服务与管理窗口

- `apps/theme/src/service_main.rs`、`service/managed.rs` 移除 `tray.rs` 的图标、菜单、隐藏窗口和线程，保留现有独立服务、单实例锁和登录设置。`registration.rs` 取消标准管道的隐式继承并静默启动服务，修复命令行已退出但调用方仍等待读完 JSON 的问题。
- `apps/theme/src/gui/view.rs`、`diagnostics.rs` 说明关窗后如何查看状态、运行诊断和主动停服。更新安装说明、帮助、示例截图与版本记录。`gui/win32/tests.rs`、`tests/desktop.rs` 验证关闭与确认停服的不同操作。旧版关窗后服务仍持锁，隔离测试检出了隐藏托盘窗口，未复现点 × 停服。
- 首轮交付校验中，原有重复卸载用例在临时标记已删除时回退到登记位置，触发本机 v0.11.1 卸载回滚及服务重启。中止测试后核对安装和系统入口，经用户授权以正常用户环境重启一次原服务，清理中断测试目录。`apps/theme/src/setup.rs` 现要求同目录标记齐全才调用安装包，重复卸载改用临时目录内的 CLI。最终复核仍为恢复后的同一进程，未升级本机安装。
- 已测试。格式、Clippy、Rust 常规 84 项、Node 核心 25 项、静默 UI 8 组、x64 打包及 3 项交付校验通过。独立桌面验证关窗后管理进程退出、无托盘窗口、服务会话不变、重开安装包和管理器可诊断、显式停服后保持停止。临时 CLI 管道用例修复前 8 秒超时，修复后在服务运行期间收到完整 JSON 与退出码。未执行注销登录或日常客户端冷启动测试。

## 2026-12-30 10:08 · 修改 · v0.11.1 跨盘安装的 ChatGPT 启动识别

- 在远端 `751ba64` 上重新应用启动修复。`apps/theme/src/windows.rs`、`apps/theme/src/windows/identity.rs`、`apps/theme/src/windows/launch.rs` 统一核对商店路径、执行别名、命令行和进程映像。目录联接导致路径不同时，核对商店目录、完整包名、映像名、卷序列号和文件 ID，保留参数、主应用身份和已有窗口保护。
- `apps/theme/src/tests/dynamic_port.rs` 保留持久连接等全部测试场景，仅在临时目录清理遇到共享冲突时限时重试。`docs/testing.md` 补充跨盘与已有窗口检查。`Cargo.toml`、`Cargo.lock` 和 `docs/版本更新记录.md` 同步补丁版本，保留远端依赖和任务卡片修复。
- 已测试。跨盘挂起接力 30 轮全部通过，创建至核验完成最长约 48 毫秒。商店版 26.1218.14179.0 在独立桌面三轮均核实动态端口和主题样式，临时目录已清理。格式、Clippy、Rust 常规 84 项、Node 核心 25 项、静默 UI 8 组、持久连接快速采样、独立设置、正式清单、跨会话多窗 38 项、x64 打包与交付物 3 项校验通过。
- 未操作日常客户端或部署到现有安装。默认配置下实际点击开始菜单的冷启动仍待独立用户验收。

## 2026-12-30 04:13 · 修改 · 任务卡片恢复与原生步骤入口

- `apps/theme/src/service/managed/plans/card.mjs` 兼容原生进度文字与触发器同层及分层的结构。实时卡片可见时收起独立或共享栏的步骤入口，保留变更统计和其他操作。首条消息短暂不可见时仅跟踪相关节点，恢复显示后重挂最新进度。定位时排除内嵌正文和隐藏的活动占位。
- `tests/plan-service.mjs` 复现合并类名后原生入口残留、消息恢复后卡片未重挂。覆盖 3 项与 5 项互换、追加带图指令、嵌套内容、原生回退和共享栏保留操作。单独更新进度和增减任务项均未触发消失。
- 已测试。正式服务、三窗生命周期、跨会话 38 项、常规 UI 8 组、Node 核心 25 项、Rust 工作区 82 项、Clippy 和交付校验 3 项通过。受沙箱影响的测试在隔离环境复跑通过。修复安装器单独构建，未在日常客户端验证截图现场。

## 2026-12-30 03:54 · 新增、修改 · 设置开关与清单显示修复

- `apps/theme/src/panel.mjs`、`apps/theme/src/settings-nav.mjs`、`apps/theme/src/service.rs`、`apps/theme/src/service/{bridge,preferences,managed}.rs` 调整独立设置页居中、精简文案，分别管理原生规划工具、主动可视化偏好和本机显示。用户级文件仅在显式切换时写入，测试使用独立目录。
- `packages/theme-core/{theme,typography}.mjs`、`packages/theme-core/src/theme.rs` 和 `apps/theme/src/{replies,structure}.mjs` 分离回复排版、图表和文件装饰，关闭时撤销对应样式及标记。保留原有主题包格式。
- `apps/theme/src/service/managed/plans/card.mjs` 按唯一轮次的首条用户消息定位，修复追加消息后卡片消失。实时卡片成功挂载后隐藏原生步骤提示。
- `Cargo.toml`、`apps/theme/Cargo.toml`、`Cargo.lock`、`README.md`、`docs/` 和 `tests/{settings-navigation,plan-service,service-ui}.mjs` 更新 v0.11.0 版本、依赖、说明、预览和回归。
- 已测试。隔离环境复现旧版左偏及追加消息丢卡。Rust 常规 82 项、核心 25 项、UI 八组、独立设置、正式清单、三窗回放、跨会话多窗、格式、Clippy、x64 打包及交付验证 3 项通过。日常客户端未操作，实际宿主显示及新会话偏好仍待实机验收。

## 2026-12-30 03:29 · 新增、修改 · 独立设置页与任务清单卡片优化

- 为主题与对话增强提供独立入口。`apps/theme/src/settings-nav.mjs`、`apps/theme/src/panel.mjs`、`apps/theme/src/service.rs` 复用 Store 设置导航的外观标识与行样式，加入选中态交接、Esc 返回、滚动位置保留、原生页面恢复及旧布局回退。修复外观提示行参与定位后反复移动的问题。
- `apps/theme/src/service/managed.rs`、`apps/theme/src/service/bridge.rs` 让清单接收和续期只跟随独立偏好与安全模式，沿用既有配置。`apps/theme/src/service/managed/plans/card.mjs` 精简标题，收起后才补充当前步骤，用内联 SVG 绘制箭头与步骤图标，进行中动画遵循系统减少动态效果设置。
- `apps/theme/src/cli.rs`、`apps/theme/src/gui/`、`README.md`、`docs/` 更新入口指引、界面示例和使用说明。`Cargo.toml`、`Cargo.lock` 同步 v0.10.0，原 v0.9.0 发行包保留在 `dist/v0.9.0/`。
- 已测试。`tests/settings-navigation.mjs` 覆盖四种开关组合、官方外观下的清单显示、原生导航、窄屏、重挂和退出恢复。`tests/plan-service.mjs`、`tests/plan-history.mjs` 覆盖图标、动效、折叠及历史恢复。工作区 Rust 79 项、核心脚本 25 项、桌面 8 组、发行包 3 项及格式与 Clippy 检查通过。日常客户端仅只读查看设置结构与样式，未部署。

## 2026-12-30 02:54 · 新增、修改 · 动态任务清单正式接入与默认安装目录

- 复用前五阶段结论。`apps/theme/src/cdp/hub*`、`apps/theme/src/service/managed.rs`、`apps/theme/src/service/managed/plans*` 接入白名单通知、合批续期、异步确认和原生虚拟行定位。卡片按帧合并增量更新，保留窗口内手动折叠和首次测高保护。
- `apps/theme/src/panel.mjs`、`apps/theme/src/service/bridge.rs` 新增开关，单独保存以兼容旧版配置。`apps/theme/src/history.rs`、`apps/theme/src/history/worker.rs` 在有界后台队列提交本地快照，分区使用 Windows 用户 SID 摘要、宿主、会话和回复。未接触 ChatGPT 账号凭据，未按该账号单独分区。
- `apps/theme/src/installer.rs`、`apps/theme/src/integration.rs` 仅对新安装采用 `~/.codex/codex-theme` 或绝对路径 `CODEX_HOME` 下的同名目录，登记实际位置并保留旧安装。`apps/theme/src/deployment.rs` 检查备份、回退和发行包边界。`Cargo.toml`、`Cargo.lock`、`apps/theme/Cargo.toml`、`README.md`、`docs/` 同步 v0.9.0、依赖、卡片示例及维护说明。
- 已测试。工作区 Rust 78 项、核心脚本 25 项、桌面 8 组、易失用户键 4 项、发行包 3 项通过。格式及 Clippy 通过。`tests/plan-service.mjs` 在隔离 Edge 验证正式通道、开关、键盘、切换、重挂、终态和跨进程恢复。`tests/plan-history.mjs` 复用原有历史回归。已分开清单与宽度设置的行类名，外观单组复跑通过。沿用前五阶段真实 Store 和 ETW 记录，本轮未部署或重新登录。

## 2026-12-30 02:18 · 修改 · 第五阶段 Store 单窗跨重启验收

- 更新 `docs/plans/动态任务清单-第五阶段持久化验证.md`。基于 `5506a1e`，在独立 Store 26.1218.14179.0 中完成一次完整重启，验证会话与回复键、数据库自动恢复及长列表首次测高。
- 已测试。原会话与 3 个回复 ID 全部匹配，单次查询恢复 3 张卡片，实时写入 0，主库摘要相同。滚回顶部后 102 个采样点的偏移均为 0 px，本轮未触发纠偏。验证代码仅在临时副本运行，无正式入口变更。

## 2026-12-29 23:37 · 新增、修改 · 第五阶段本地持久化和历史恢复试验

- 在 `docs/plans/动态任务清单-第五阶段持久化验证.md`、`docs/testing.md` 记录未来新装默认路径 `~/.codex/codex-theme/` 和安装根下 `.local/data/` 的历史位置，当前安装器保持原状。
- 修改 `apps/theme/Cargo.toml`、`Cargo.lock`、`apps/theme/src/tests.rs`，新增 `apps/theme/src/tests/history.rs`。仅在测试服务使用 SQLite 验证批量事务、分区、版本和异常恢复。
- 新增 `tests/plan-history.mjs`、`tests/plan-history-client.mjs`、`tests/plan-store.mjs`，修改 `tests/plan-world.mjs`、`tests/plan-card.mjs`、`tests/plan-dom.mjs`、`tests/plan-scaling.mjs`。复现并修正历史折叠丢失、只有终态时遗漏更新，增加进程重建与空闲对照。
- 已测试。独立 Edge 与服务重启、未提交事务中断、10,240 行容量、普通权限和 ETW 对照通过。Rust 工作区 76 项、核心 25 项、卡片回放、窗口、性能分组和桌面全量 8 组通过。真实 Store 跨登录回复键和长会话测高仍待验证。

## 2026-12-29 22:53 · 新增、修改 · 任务清单第四阶段多窗验证

- 修改 `tests/plan-card.mjs`、`tests/plan-lifecycle.mjs`，新增 `tests/plan-windows.mjs`。解决测试渲染器固定绑定初始时间线、后台换页保留旧卡和零高度行错失恢复的问题。记录点击来源，检查独立折叠与测高时序。
- 更新 `docs/testing.md`，新增 `docs/plans/动态任务清单-第四阶段验证.md`。记录独立 Store 三窗两会话三轮的事件、归属、终态、重挂与清理结果，区分保留隐藏列表和整体替换。
- 已测试。多窗 38 项、第三阶段卡片回放、快速渲染计量、核心 25 项、性能单组与桌面全量 8 组通过。实机确认晚进入不补旧卡、后续新轮次可挂载，复现一次终态后脚本点击展开。真实首次测高瞬移仍待长会话复测。仅修改试验和文档。

## 2026-12-29 22:20 · 修改 · 第三阶段 Store 原生虚拟列表验证

- 涉及 `tests/plan-card.mjs`、`tests/plan-lifecycle.mjs` 和 `docs/plans/动态任务清单-第三阶段*.md`。
- 根据独立登录实测适配内层行键与隐藏会话占位，交由宿主管理虚拟测高，并对首行首次恢复的等高偏移增加一次可取消的修正。仅限试验。
- 已测试。5 轮原生回复含中断，阅读偏移从 70.4 px 降至 0.3 px，4 次原生往返及宽度变更通过。核心、卡片回归、快速计量和全量桌面静默复测通过。独立 Store 启动器自动清理遇到文件锁，退出码 101，后续清理复核通过。第二轮折叠变化和中断轮首次绘制仍待复查。

## 2026-12-29 21:53 · 新增 · 动态任务清单第三阶段隔离验证

- 涉及 `tests/plan-{card,dom,lifecycle,render,scaling,trial,world}.mjs`、`docs/testing.md` 和 `docs/plans/动态任务清单-第三阶段验证.md`。
- 为验证最小卡片在回复换行、回收及终态下的行为，复用异步合批与三窗匿名回放，加入隔离世界增量绘制、折叠、滚动与渲染计量。修正同帧中间值造成的多余写入。试验限测试页。
- 已测试。70 条回放、12 次虚拟回收、异步故障、480 组渲染计时、12 段 ETW、核心及全量静默 UI 通过。真实 Store 列表待独立登录复验。

# 操作记录

## 2026-12-29 21:33 · 新增、修改 · 任务清单异常控制延迟专项

- `apps/theme/src/service/managed.rs`、`apps/theme/src/service/managed/plan_trial.rs` 在独立测试构建中复用 Hub 应答与到期事件，按当前文档管理双侧确认和撤销。保留合批发送、6 秒续期、20 秒失联自清与同步对照。
- `tests/plan-control.mjs`、`tests/plan-trial.mjs`、`tests/plan-scaling.mjs` 覆盖挂起单侧应答期间的停服、外部开关、安全模式、关闭、重载和销毁。`docs/testing.md`、`docs/plans/动态任务清单-第二阶段异常控制延迟验证.md` 记录 42 项主对照、6 项互换窗口补测和 24 段正常调度。挂起约 1.5 秒后触发停服，实测同步 2,505.53 ms，异步 13.15 ms。
- 已测试。ETW 事件及缓冲丢失为零，480 轮均完成配对。三窗故障与生命周期、格式、Clippy、工作区 Rust、核心、性能、完整 UI、桌面静默、非测试目标标记检查均通过。仅模拟续期应答延后，渲染进程真正卡死时的同步清理耗时未测。

## 2026-12-29 21:11 · 新增、修改 · 任务清单双世界续期合批试验

- `apps/theme/src/cdp/hub.rs`、`apps/theme/src/cdp/hub/transport.rs`、`apps/theme/src/service/managed.rs`、`apps/theme/src/service/managed/plan_trial.rs` 在测试构建按最多五窗集中提交双侧续期，逐条独立确认。部分超时轮从发出时计算下次期限，健康窗口续期间距实测从 9.97 秒恢复至 6.05 秒。
- `apps/theme/src/cdp/hub/tests.rs`、`tests/plan-trial.mjs`、`tests/plan-scaling.mjs` 增加取消、乱序、迟到、批中断连、健康窗保活和多窗采样。`docs/testing.md`、`docs/plans/动态任务清单-第二阶段合批续期验证.md` 记录同场对照。相对串行，1、3、5 窗空闲就绪中位数分别下降 41.8%、77.2%、80.1%。
- 已测试。ETW 36 段共 718 轮，事件及缓冲丢失为零。超时修正后复跑三窗故障与生命周期、五窗短测、格式、Clippy、Rust、核心、完整 UI、桌面静默及非测试构建检查。未打包，未部署。后续需验证异常等待对外部控制延迟的影响。

## 2026-12-29 20:46 · 新增、修改 · 回复内任务清单第二阶段试验

- `apps/theme/src/service/managed.rs`、`apps/theme/src/service/managed/plan_trial.rs`、`tests/plan-world.mjs`、`tests/plan-trial.mjs` 新增仅隔离测试启用的预过滤、快照增量、终态和独立续期，核对第一阶段三窗 70 条通知。修正超额拒收时单侧提前淘汰，验证同文档重连、安装回滚、单侧失联、正常退出与冻结恢复。
- `apps/theme/src/deployment.rs` 增加发行包试验标记排除断言。`docs/testing.md`、`docs/plans/动态任务清单-第二阶段验证.md` 记录复验方法及性能对照。相对 v0.8.0，空闲 120 秒切入中位数 113 → 177，就绪 81 → 141，仅双侧续期已产生同等就绪增量。下一步优先验证两条定向命令合批与独立确认。
- 已测试。三窗专项、页面计时、共享标记对照、格式、Clippy、工作区 Rust、核心、性能分组、全量 UI、桌面静默检查及非测试目标标记检查通过。ETW 首轮截断后完整重测，20 段均有效。发行包新断言待下次打包验证。未加入正式卡片或变更发布版本。

## 2026-12-29 04:57 · 修改 · 侧栏更新入口对比度

- `packages/theme-core/theme.mjs` 让更新按钮和下载进度环根据强调色亮度使用黑色或白色图标，避免侧栏通用图标色覆盖。悬停时加强对比，保留点击区域和键盘焦点。
- `tests/frontend-ui.mjs` 在隔离页面复现问题并覆盖两种主题、悬停、键盘焦点、下载中状态和相邻图标。草墨石砚配色的图标对比度由 2.63∶1 提升至 6.23∶1。
- 已测试。布局分组、核心逻辑、Rust 工作区与主题包、全部无头 UI 和桌面静默检查通过。使用宿主结构与模拟图标验证，未触发真实更新。

## 2026-12-29 04:54 · 重构 · 服务主循环事件化

- `apps/theme/src/{wake,service,service_main,service/managed,controls,catalog}.rs` 增加目录、线程、进程和启动结果通知，按最近业务期限等待，消除固定 350 ms 上限及字体短轮询。目录通知不可用时以 250 ms 复核。
- `apps/theme/src/{cdp,cdp/hub,cdp/hub/transport,cdp/hub/tests}.rs` 增加入站与退出提示，覆盖合并通知和断连。不改变传输读写、心跳及续期策略。
- `tests/{service-wake,connection-baseline}.mjs`、`docs/testing.md`、`docs/plans/v0.8.0-服务主循环事件化验证.md` 增加外部控制测试、超时计数回归和三版对照。`Cargo.toml`、`Cargo.lock`、`docs/版本更新记录.md` 同步 v0.8.0。
- 已测试。格式、Clippy、Rust 工作区、核心、全量 UI 和桌面检查通过。隔离服务空闲 120 秒 ETW 切入由 943 降至 113，就绪由 437 降至 82。跨窗 300 次无失败，外部控制、后台任务、失联重建、冻结恢复、导入过期及字体压力通过。未部署至日常客户端。

## 2026-12-29 04:17 · 重构 · v0.7.0 常驻传输调度

- `apps/theme/src/cdp/hub/transport.rs`、`apps/theme/src/cdp/hub/transport/events.rs` 将发送通知、停止和网络事件纳入同一等待，消除静默读超时与活跃短读。保留主循环、队列限额、写入期限和失联策略，补充通知合并、写入受阻及退出测试。
- `Cargo.toml`、`Cargo.lock`、`docs/版本更新记录.md` 同步版本。`docs/plans/v0.7.0-传输层事件化验证.md` 记录独立 ETW 复测和限制。空闲 120 秒就绪事件从 1,570 降至 437，切入从 2,238 降至 943。主循环就绪持平，切入增加 224 次。
- 已测试。格式、Clippy、离线工作区、Node 核心、全部 UI 和桌面检查通过。300 次跨窗操作零失败，半开连接、独立 Store 重连与自清、字体压力、窗口冻结、首帧和多窗导入通过。仅使用隔离实例。

## 2026-12-29 00:35 · 修复、新增 · v0.6.0 实机补验与 v0.6.1 单窗口导入

- 原因与结果　双窗同时确认导入时连续两次只有一份落盘。按用户决定，`apps/theme/src/catalog.rs`、`apps/theme/src/service/`、`apps/theme/src/panel.mjs` 只允许一个窗口保有待确认包，其他窗口提示占用并暂时停用导入和移除。支持取消、离开设置、关窗、超时释放和过期令牌拒绝。
- 已测试　`tests/window-import.mjs`、`apps/theme/src/tests/`、`apps/theme/src/tests.rs`、`apps/theme/src/cdp/hub/tests.rs`、`apps/theme/src/deployment.rs`、`apps/theme/src/integration.rs` 增加多窗、半开、真实 Store 重建和发行进程跨版测试。首轮 S3 暴露单会话夹具未执行外层重连，接入完整常驻循环后第二轮通过。仅服务发行程序在临时目录实测升级、回退、再升级和卸载，注册表使用易失键。三轮资源对照已补齐，空闲上下文切换增加。
- 交付　`Cargo.toml`、`Cargo.lock`、`README.md`、`docs/CodexTheme.txt`、`docs/testing.md`、`docs/plans/` 和 `docs/版本更新记录.md` 已同步。修复版 Rust 64 项、核心 25 项、全量 UI 和桌面各 8 组、双窗 300 次、Clippy、格式与发行文件校验通过。原包保留在 `dist/v0.6.0/`，修复版在 `dist/`。
- 待测试　独立用户真实登录、原版图标冷启动与完整升级链路、精确线程唤醒。详见[实机补验记录](plans/v0.6.0-阶段验证记录.md#实机补验与-v061-单窗口导入)。

## 2026-12-28 23:12 · 重构、修改、新增 · v0.6.0 正式切换与本地交付

- 目标与变更　`apps/theme/src/service.rs`、`apps/theme/src/service/`、`apps/theme/src/cdp/`、`apps/theme/src/panel.mjs`、`apps/theme/src/sheet.mjs` 移除旧常驻轮询和开发选择开关，统一使用持久连接。保留启动监听、独立诊断和受限的目录补全，改进续期、交互调度与大字体读取，避免高频控制阻塞分块。
- 已测试　`apps/theme/src/tests/dynamic_port.rs`、`apps/theme/src/deployment.rs`、`tests/` 覆盖离线 Store、短连接诊断、双窗、冻结与回收、首帧、合成卡片、真实包升级、模拟验活超时、回退和离线修复。Rust 64 项、Node 25 项、Clippy、格式、全量及桌面各 8 组通过。外观与空闲各 10 分钟无周期枚举和重复握手。双窗曾有一次超时，补充失败采样后三轮共 300 次通过。
- 交付　`Cargo.toml`、`Cargo.lock`、`README.md`、`docs/testing.md`、`docs/版本更新记录.md` 已同步。x64 交付文件位于 `dist/`，保留旧版于 `dist/v0.5.0/`。详见 [阶段验证记录](plans/v0.6.0-阶段验证记录.md)。
- 待测试　暂缓对外发布。需在独立登录用户下验证联动与实际升级，补整机唤醒、半开连接、多轮资源对照与多窗导入。真实任务卡片链路缺独立测试身份，保持试验范围。

## 2026-12-28 22:25 · 新增、修改 · 阶段 4 首帧预注与撤销

- **实现**　`apps/theme/src/preload.mjs`、`sheet.mjs`、`service/managed.rs`、`cdp/hub.rs` 和 `packages/theme-core/src/theme.rs` 维护按会话生效的最小配色脚本与单表接管，保留增量主题边界。
- **已测试**　`tests/preload.mjs` 明暗各 20 次、退出和撤销、连续异常交接、全量 UI、Rust、核心与 Clippy 通过。下一步迁移正式路径，验证打包与安装。

## 2026-12-28 22:20 · 新增、修改 · 阶段 3 事件与交接

- **实现**　`apps/theme/src/service/`、`catalog.rs`、`controls.rs`、`panel.mjs` 改用具名世界事件和完整快照，分开维护与配置操作，增加跨进程归属记录和缺失即重挂。
- **已测试**　`tests/hub-events.mjs`、`service-handoff.mjs`、`card-pilot.mjs`、双窗 100 次、Hub UI 8 组、离线 Store、Rust 64 项、核心 25 项和 Clippy 通过。详见[阶段记录](plans/v0.6.0-阶段验证记录.md)。下一步验证首帧预注与撤销。

## 2026-12-28 22:10 · 修改 · 持久 CDP 阶段 2 验收

- **完成**　按确认的范围保留变更文件行的目录补全。`apps/theme/src/service/directory.mjs`、`service/managed.rs`、`panel.mjs`、`sheet.mjs` 与 `packages/theme-core/file-labels.mjs` 将兼容逻辑限制为主文档内按行显示，释放面板时撤销。目录不传入 Rust。
- **已测试**　`tests/service-ui.mjs` 原失败组、新路径 8 组、离线 Store、Rust 62 项、核心 25 项和 Clippy 全部通过。阶段 2 与前述未提交工作合并为一个阶段提交。下一步迁移事件与交接。

## 2026-12-28 22:00 · 新增、修改 · 持久 CDP 阶段 2 进行中

- **目标**　用持久控制通道承载原有面板和状态交换，保留旧路径对照。
- **进度**　`apps/theme/src/service/managed.rs`、`service.rs`、`cdp/`、`panel.mjs`、`diagnostics.rs`、`packages/theme-core/src/lib.rs` 接入具名世界、目录分片、字体分块与计算样式探针。测试入口见 `docs/testing.md`。阶段 0、1 已分别提交为 `4558db8`、`2dfca3a`。
- **已测试**　常规 Rust 62 项、Clippy、Node 核心 25 项、旧路径无头 8 组、新路径 width / appearance / fonts / performance、短时连接计数、离线 Store 持久连接挂载与撤销通过。
- **阻塞**　新路径 service 组保留原断言失败。隔离世界能读取明示路径，无法读取默认世界 React 组件的工作目录。保持当前改动未提交，待确定目录补全兼容策略。详见[阶段记录](plans/v0.6.0-阶段验证记录.md)。解决后复跑新路径服务组和全量回归，再推进阶段 3。

## 2026-12-28 21:44 · 新增、修改 · 持久 CDP 阶段 1

- **目标**　建立可独立验证的浏览器 Hub，保持原常驻服务路径。
- **新增与修改**　`apps/theme/src/cdp/hub.rs`、`cdp/hub/transport.rs`、`cdp/hub/tests.rs` 在测试构建接入 `cdp.rs`。严格核对版本端点、监听归属与目标，按会话和文档路由，使用有界收发、超时和重连退避。移动测试计数模块以通过 Clippy。
- **已测试**　离线 Rust 工作区 61 项通过，含 Hub 6 项。沙箱内无法查询监听端口归属，保留校验并在沙箱外用本轮本机回环端口重跑。Clippy 全目标通过。
- **下一步**　阶段 2 用真实隔离目标验证正式挂载、分块与诊断。

## 2026-12-28 21:41 · 新增、修改 · 持久 CDP 阶段 0

- **目标**　复用历史实测，建立可复跑的隔离验证入口，校准旧服务连接、双窗、交接与字体参数。
- **新增与修改**　`tests/` 下新增清单回放、浏览器探针、字体压力、连接基线、双窗和重启专项，接入性能组及核心测试。`apps/theme/src/cdp.rs`、`tests.rs`、`tests/dynamic_port.rs` 增加测试计数与离线 Store 入口。方法与结果见 `docs/testing.md` 和[阶段记录](plans/v0.6.0-阶段验证记录.md)。
- **已测试**　核心 25 项、无头 performance 和 service 组、Edge 与 Store 各 640 批、两款字体共 20 组对照、两组各 10 分钟基线、双窗 100 次操作和 5 次测试服务启动。异常重启验活 22.24 秒，需实现精确交接。
- **下一步**　独立验证阶段 1 Hub。真实原生通知与流量缺少隔离测试身份，保持未验证。加载与资源开销待正式服务路径复核。

## 2026-12-28 03:19 · 新增、修改 · 双模式部署与管理窗口

- **目标**　普通用户通过图形管理器完成安装与维护，自动化可单独部署和卸载服务。检查更新统一使用 ChatGPT 外观面板。
- **新增**　`apps/theme/src/gui/`、`manager.rs`、`tray.rs`、`cli.rs`、`installer.rs`、`integration.rs`、`apps/theme/resources.rs`。实现安装引导、服务控制、图形诊断、托盘、当前用户命令入口、开始菜单和卸载记录，支持模式转换与自卸载。
- **修改**　`apps/theme/src/` 的部署、注册、状态、更新及面板逻辑，`Cargo.toml`、`Cargo.lock`、`apps/theme/` 构建配置和 `scripts/package.ps1`。按模式写入组件，支持旧快照、离线修复和失败恢复，发布源固定到 Zhosolune/CodexTheme。同步 `README.md`、`docs/` 和 v0.5.0 记录。
- **已测试**　`apps/theme/src/tests/desktop.rs`、`tests/service-ui.mjs` 等。常规 Rust 测试 55 项、Clippy、核心 24 项、无头 UI 8 组、隔离注册表 4 项、实际交付物 3 项、独立桌面安装与管理窗口导航通过。实测正式版查询返回尚无公开发行版。
- **待测试**　独立 Windows 用户的实际登录、托盘菜单与商店客户端冷启动联测，以及首个正式发行包的在线升级。模式转换测试在临时目录及易失注册表中执行，使用模拟服务验活。

## 2026-12-27 23:27 · 重构 · v0.4.0 原版启动与登录迁移

- **重构** `apps/theme/src/service.rs`、`apps/theme/src/windows/launch.rs`、`apps/theme/src/windows/processes.rs`。为减少原版入口漏检，在主题库加载前建立基线，前 30 秒按约 15 毫秒采样，随后约 30 毫秒。保留完整快照并有限重试读取，统一带空格路径识别，核验搜索宿主。保留已有实例、窗口、启动来源和工作进程保护。
- **删除、修改** `apps/theme/src/links.rs`、`apps/theme/src/changes.rs`。移除图标生成、客户端入口接管和定时修复。按归属一次性恢复两代参数的历史入口，保护用户修改和已删除的入口，旧商店路径失效时恢复为官方应用项。暂留可能仍被引用的本地图标缓存。
- **新增、修改** `apps/theme/src/login.rs`、`apps/theme/src/registration.rs`、`apps/theme/src/setup.rs`、`apps/theme/src/diagnostics.rs`、`apps/theme/src/maintenance.rs`。通过 HKCU Run 登记登录命令。安装事务支持冲突保护和失败撤销，旧更新器退出后补迁移。首次安装或迁移默认开启，后续修复保留关闭选择。同步 `Cargo.toml`、`Cargo.lock`、`README.md` 和 `docs/` 下的安装、维护、测试及版本说明。
- **已测试**。格式和 Clippy 严格检查通过。工作区 Rust 常规测试 47 项、Node 核心 24 项、无头 UI 全部 8 组和交付校验 3 项通过。另在易失测试键、临时快捷方式和隔离商店进程验证登录项生命周期、旧入口恢复、商店别名及 30 轮挂起接力，创建至核验完成 P50 43.9 毫秒、P95 58.8 毫秒、最大 122.5 毫秒。3 轮不可见桌面实测均发现动态端口并验证正式主题样式。构建 x64 完整安装器和在线分包。
- **待测试**。真实登录竞争、开始菜单、桌面、任务栏、搜索点击及默认用户配置下的单实例交接需使用独立 Windows 测试用户。挂起测试模拟外壳来源。未安装到日常环境，未操作日常客户端。

## 2026-12-27 22:49 修改 · 正式接入动态 CDP 端口（v0.3.0）

- 目标与原因：解除固定端口占用对原版图标联动和快捷方式的影响，保留商店身份与更新检查能力。
- 修改：`apps/theme/src/windows.rs`、`windows/launch.rs`、`links.rs`、`registration.rs`、`service.rs`、`diagnostics.rs`（均在 `apps/theme/src/` 下）统一动态参数、安装标识、进程监听核验、重试、入口迁移及旧版回退。同步 `Cargo.toml`、`Cargo.lock`、`README.md`、`docs/Agent维护.md`、`docs/CodexTheme.txt`、`docs/testing.md` 和 `docs/版本更新记录.md`。
- 已测试：格式、Clippy、44 项 Rust 测试、24 项核心测试、8 组静默 UI、3 项启动与入口专项及 3 项交付校验通过。旧端口占用时通过挂起进程接力测试，六处临时快捷方式迁移、回退、还原通过。
- 已测试：`apps/theme/src/tests/dynamic_port.rs` 在商店版 26.1218.6710.0 的三轮独立窗口中核对包身份、动态端口和主题计算样式。联网独立窗口保持主题，约 303 秒后收到官方更新清单 HTTP 200。
- 待测试：接力测试模拟外壳来源，实际开始菜单点击、默认配置单实例及手动检查更新留待独立 Windows 测试用户验收。未部署至日常服务，未安装宿主更新。

## 2026-12-27 20:32　修改、新增　保留 ChatGPT 商店包身份（v0.2.1）

- 修改 `apps/theme/src/windows.rs`、`apps/theme/src/windows/launch.rs`，新增 `apps/theme/src/windows/identity.rs`，调整 `apps/theme/Cargo.toml`。直接启动官方 EXE 时进程缺少包身份，官方更新器无法初始化。改为核对包族专属别名，挂起创建候选，验证包全名、主应用标识、路径和参数后再决定重开。校验失败时保留原版启动。
- 修改 `apps/theme/src/links.rs`、`apps/theme/src/registration.rs`、`apps/theme/src/service.rs`、`apps/theme/src/diagnostics.rs`。安装、修复和巡检迁移受管入口，诊断增加别名、旧入口和运行身份检查。旧窗口不注入，等待用户完全退出后重开。
- 修改 `apps/theme/src/tests/dynamic_port.rs`、`Cargo.toml`、`Cargo.lock`、`README.md`、`docs/CodexTheme.txt`、`docs/Agent维护.md`、`docs/testing.md`、`docs/版本更新记录.md`，补充隔离更新验证、分发说明和版本。
- 已测试。真实别名挂起核验、六处临时快捷方式迁移与还原、三轮隔离 CDP 均通过。Store 版 26.1218.6710.0 在独立桌面、临时配置下等待策略后，约 306 秒收到官方更新清单 HTTP 200，公开清单版本与安装包一致。Rust 44 项、核心规则 24 项、静默 UI 8 组、Clippy、格式、打包和交付验收 3 项通过。未操作日常客户端，未测试真实用户点击开始菜单或应用内菜单、安装新版本。

## 2026-12-27 19:36 修改｜减淡变更列表的文件名字色

- `packages/theme-core/theme.mjs` 将文件名默认色调为当前文字色的 80%，减轻视觉重量，保留目录的 60% 和主题显式配色。`tests/core.test.mjs` 覆盖常驻版与预览版。
- 已测试。浅色和深色对照、24 项核心测试、8 组静默 UI 及 3 项交付检查均通过。`dist/CodexTheme-Setup-x64.exe` 已同版更新本机 0.2.0 服务，核对 1 个窗口主题生效，回退备份与调整前的服务摘要一致。

## 2026-12-27 19:31 新增、修改｜使用 Symbols 图标并更新主题服务至 v0.2.0

- `packages/theme-core/file-labels.mjs`、`scripts/import-symbols.mjs` 内置 Symbols 0.0.21 的 204 个文件图标和 72 个目录图标定义，替换自绘图案和字体测量。按文件名、复合后缀及扩展名匹配，在正文和变更列表中以 16px 复用原始 SVG，改善小尺寸笔画和对齐。目录保留现有文字布局。
- `docs/主题许可.txt` 和共享核心保留完整 MIT 许可。更新 `README.md`、`docs/testing.md`、`Cargo.toml`、`Cargo.lock` 和 `docs/版本更新记录.md`。
- `tests/core.test.mjs`、`tests/layout.mjs`、`tests/performance.mjs` 已测试。23 项核心、8 组静默 UI、40 项常规 Rust、Clippy 和 3 项交付检查通过。核对全部图标源码、解码及映射，150% 缩放下两处 Markdown 和一处 YAML 与参考截图逐像素一致。
- `dist/CodexTheme-Setup-x64.exe` 完成 0.1.1 至 0.2.0 原地更新。服务摘要、原端口、启动联动、回退备份及单实例已核验，独立只读验证确认 1 个窗口主题已生效。

## 2026-12-27 19:00 修改｜缩小文件图标并更新本机主题服务

- `packages/theme-core/file-labels.mjs` 保留 16px 占位和原中心，将 SVG 图案等比缩至 80%，降低正文和文件列表的图标视觉重量。Markdown 改用 18 × 8 的矢量轮廓，统一字母与箭头的高度。
- `tests/layout.mjs` 补充占位、字符和文档高度、Markdown 宽高检查。已测试，100% 至 200% 五档缩放均有抗锯齿过渡，150% 下 Markdown 实测 17 × 8 像素。8 组静默 UI、22 项 Node 核心、40 项常规 Rust 测试及打包后交付验证通过。
- `scripts/package.ps1` 生成本地 0.1.1 安装包。首次替换遇到文件读写失败并自动撤销，等旧进程完全退出后原地升级成功。已核对服务程序摘要、原端口、回退备份及单实例，独立只读验证确认 1 个窗口主题生效。

## 2026-12-27 08:18 修改｜对齐正文引用和变更列表的文件图标

- `packages/theme-core/file-labels.mjs` 按字形可见边界计算大小和中心，修正不同图标共用固定基线造成的偏移，居中文档轮廓和正文行内图标，保留文件名起点与图标复用。
- `tests/layout.mjs` 增加两倍缩放下的像素检查，覆盖正文行号链接和五类文件行，核对图标列中心与文字中线。
- 已测试。旧实现复现齿轮上偏，修改后 8 个静默 UI 分组、22 项 Node 核心测试、40 项 Rust 测试通过，另有 9 项按默认配置忽略。使用隔离页面和测试服务，未操作日常客户端。

## 2026-12-27 08:08　修改、新增　原版入口可靠性与动态端口验证（v0.1.1）

- 修改 `apps/theme/src/service.rs`、`apps/theme/src/windows.rs`、`apps/theme/src/windows/launch.rs`。解决同步阻塞和重开后固定冷却导致的漏检。独立线程每轮等待 50 毫秒，保留 500 毫秒发现和 400 毫秒核验上限，短暂等待入口巡检锁，跳过未知直接子进程。10 秒内最多自动重开 3 次，重开出错暂停 10 秒。
- 新增 `apps/theme/src/tests/dynamic_port.rs`，修改 `apps/theme/src/tests.rs`、`apps/theme/Cargo.toml`。独立桌面和配置下启动 Store 版 26.1218.6710.0，三轮均通过动态端口文件、回环归属、应用页及文档就绪检查。正式入口沿用安装端口，默认配置的端口文件位置、旧文件处理和迁移尚待独立 Windows 用户验证。
- 修改 `Cargo.toml`、`Cargo.lock`、`README.md`、`docs/CodexTheme.txt`、`docs/testing.md`、`docs/版本更新记录.md`，同步版本、短时保护与隔离测试方法。
- 已测试。Rust 常规 40 项、Clippy、格式、核心规则、全部 8 组静默 UI、独立 Store 动态端口测试及 3 项交付验收通过。待测试。新用户下实际点击原版开始菜单图标的端到端验证，未操作日常客户端。

## 2026-12-27 06:03 修改 · 原版 ChatGPT 冷启动超时与快速重开漏检

- 目标：解决 WMI 查询耗时接近 500 毫秒导致启动核验超时，以及普通实例退出后短时间内再启动可能漏检的问题。
- 重构：`apps/theme/src/windows.rs`、`apps/theme/src/windows/processes.rs`、`apps/theme/Cargo.toml`、`Cargo.lock`。以原生进程快照和同会话候选进程查询替换 WMI，保留商店路径、主实例、父进程和回环归属判断。
- 修改：`apps/theme/src/windows/launch.rs`、`apps/theme/src/service.rs`、`apps/theme/src/links.rs`。分开限制发现和核验耗时，最终检查窗口、渲染与工作进程，持续跟踪普通窗口退出后的新进程并在重开后加速连接。
- 新增：`apps/theme/src/diagnostics.rs`、`apps/theme/src/maintenance.rs`、`README.md`、`docs/Agent维护.md`、`docs/CodexTheme.txt`、`docs/testing.md`。记录上次冷启动的时间、核验耗时和判定，诊断显示本轮进程检查耗时。
- 已测试：格式与 Clippy、Rust 工作区 37 项、核心 22 项、静默 UI 8 组、交付物 3 项通过。原版普通窗口只读核验 5 轮为 14.5～16.9 毫秒，均保留原进程。首次更新后旧版恢复，重试成功，已核对服务文件、运行状态、开关、原版图标和回退备份，部署后进程检查 18 毫秒。
- 待测试：用户自行完全退出 ChatGPT 后从原版图标重开，再用 verify 检查实际主题。更新期间保留当前无调试参数的普通窗口。

## 2026-12-27 05:02 新增、修改 · 原版 ChatGPT 图标冷启动联动

- 目标：从开始菜单原版图标启动时尝试自动应用主题，不再额外创建应用图标。
- 新增：`apps/theme/src/windows/launch.rs`、`apps/theme/src/windows.rs`、`apps/theme/Cargo.toml`。显式开启后，仅在没有主实例时检测新进程，核对包标识、路径、来源、会话、窗口、参数与时限，符合条件时结束刚启动的进程并带回环参数重开一次。
- 修改：`apps/theme/src/service.rs`、`apps/theme/src/links.rs`、`apps/theme/src/registration.rs`。增加冷却和安装互斥，保留已有快捷方式的维护和还原，取消新增或补建专用入口。卸载清除联动开关。
- 修改：`apps/theme/src/setup.rs`、`apps/theme/src/maintenance.rs`、`apps/theme/src/diagnostics.rs`、`README.md`、`docs/Agent维护.md`、`docs/CodexTheme.txt`、`docs/testing.md`。增加安装选择、start-menu 命令、诊断及验证说明。
- 已测试：格式、Clippy、Rust 工作区 32 项、核心测试、8 组静默 UI 和 3 项安装包验证通过。进程重开仅使用本轮测试子进程。
- 待测试：在独立 Windows 测试用户下验证商店原版入口的实际冷启动、联动关闭与卸载恢复。没有重启日常客户端。

## 2026-12-27 04:34 · 新增、重构 · GitHub 分发与维护

- 目标是保持离线安装、原生常驻与个人数据隔离，支持发行检查、在线升级、上一版回退、宿主保护、安全模式及 Agent 维护。
- `apps/theme/src/{deployment,registration,changes,setup}.rs` 提取安装事务，按白名单备份、恢复，复用安装锁，校验目标版本和窗口样式。`apps/theme/src/{release,https,maintenance,controls,service,service_main,diagnostics,windows,lib}.rs`、`apps/theme/src/panel.mjs` 接入发布策略、维护界面和 CLI。`apps/theme/Cargo.toml`、`Cargo.lock` 复用 SHA-256、URL 与 WinHTTP。
- `scripts/package.ps1`、`.github/workflows/windows.yml` 拆出程序及字体更新包。`tests/{host,service-ui}.mjs` 验证隔离窗口、更新说明、安全模式和配置恢复。`README.md`、`docs/{Agent维护.md,CodexTheme.txt,testing.md}` 补充用户和 Agent 操作、验证及发行条件。
- 已测试。Rust 常规 28 项、核心脚本 22 项、静默 UI 8 组、格式与 Clippy 均通过。沙箱内端口归属查询受限，单项及完整回归在沙箱外隔离通过。x64 打包及交付检验 3 项通过，含完整载荷备份还原、分包摘要和字体复用、临时目录发布版 CLI JSON 与错误码。模拟发行、注册和验活失败，不接入个人环境。
- 待测试。发布仓库未配置，默认离线，尚需实际 GitHub 不可变 Release 联调及全新 Windows 用户交互式安装、升级、回退和卸载。明确不兼容清单暂空，拦截使用测试样本验证。未操作日常客户端、常驻服务或远程仓库。

## 2026-12-27 04:09 · 修改 · 修复 Mermaid 默认节点文字与底色相同

- `packages/theme-core/theme.mjs` 在主题指定强调色时，用低优先级的 `--mermaid-node-color` 单独设置默认节点底色，兼顾强调文字和图表正文。保留全局强调色、显式图表样式与主题包格式。
- `tests/core.test.mjs`、`tests/service-ui.mjs` 覆盖 23 套内置主题的对比度、增量主题边界、根变量覆盖与切回基础主题清理。
- 已测试。在隔离 Edge 中用客户端 26.1218.6710.0 的静态配色和图表模块复现同色问题，逐项验证背景、文字和专用变量。草墨石砚默认节点对比度由 1:1 提升至 5.09:1，浅色与深色对照中的显式配色、判断节点及连线标签保持原样。50 份样式输出除图表变量外完全相同。核心 22 项、Rust 常规 22 项、静默 UI 8 组和 x64 安装包校验通过。未操作日常客户端。

## 2026-12-27 02:57 · 新增、修改 · 安装恢复与只读诊断

- 目标与原因：保留 Windows 原生安装和常驻方式，解决缺少启动入口时无法安装、更新异常覆盖旧文件以及难以确认主题是否生效的问题。
- `apps/theme/src/{links,registration,changes,setup}.rs` 增加当前用户 Codex 入口和 OpenAI 分组识别、独立入口创建及卸载保护。安装器记录本轮写入，失败时逆序恢复并按原运行状态尝试重启旧服务。进程内快照不覆盖断电或强制退出。
- `apps/theme/Cargo.toml`、`apps/theme/src/{lib,service_main,service,diagnostics,tests}.rs`、`apps/theme/src/panel.mjs` 新增 doctor、verify 及 JSON 输出，检查启动项、随包字体、端口归属、本轮服务标记和窗口实际样式。任务栏只做提示。
- `tests/host.mjs`、`tests/service-ui.mjs`、`docs/testing.md`、`docs/CodexTheme.txt`、`README.md` 补齐隔离验证与使用说明。
- 已测试：Rust 常规 22 项、核心脚本 21 项、静默 UI 全部 8 组、服务组复测、格式、Clippy、x64 打包和交付物验证通过。发布程序在临时目录验证未安装状态、中文输出、JSON 和退出码。待测试：干净 Windows 用户下完整交互式安装、更新和卸载，未操作日常客户端。

## 2026-12-27 02:45 修改 · 恢复默认彩色表情

- `packages/theme-core/typography.mjs` 配置字体时使用 `font-variant-emoji: unicode`，避免等距更纱 Slab 抢先绘制单色对勾和叉号。客户端的 `font` 简写会重置继承值，因此在正文、输入和代码区域一并设置。保留原字体顺序及显式变体选择符。
- `tests/frontend-ui.mjs`、`tests/layout.mjs`、`tests/service-ui.mjs` 新增混排像素对照和主题启停检查，覆盖正文、列表、表格、标题、代码与输入框。
- 已测试。隔离 Edge 复现后验证三种表情与显式彩色变体像素一致，普通符号及中英文排版保持原样。核心 21 项、Rust 常规 15 项、静默 UI 全部 8 组和 x64 安装包校验通过。未操作日常客户端或替换常驻服务。

## 2026-12-26 22:39 修改 · 正文文件链接与变更列表共用 SVG 图标

- 修改 `packages/theme-core/file-labels.mjs`、`apps/theme/src/panel.mjs` 和 `apps/theme/src/replies.mjs`。按图案与颜色在页面内按需创建 SVG 符号，助手回答内的工作区文件和变更行共用引用。保留原生图标槽、文件名和交互，沿用回答局部监听处理改名、复用与清理。独立预览继续输出完整图标。
- 修改 `tests/frontend-ui.mjs`、`tests/layout.mjs`、`tests/performance.mjs`、`docs/testing.md`。五种图案在预览、变更行及两种正文图标坐标系下逐像素一致。200 个同类链接共用一个符号。隔离 Edge 交替对照四轮，每 30 次悬停均重算 30 次，单次样式计算均约 0.048 ms，模拟设置移除布局中位数在 0–0.1 ms 之间。
- 已测试。核心 21 项、Rust 常规 15 项、格式、Clippy、静默 UI 全部 8 组及安装器交付校验通过。仅只读核对日常客户端的图标结构，未替换或重启正式服务。

## 2026-12-26 21:08 修改 · 降低表格与输入框的样式重算开销

- 修改 `apps/theme/src/structure.mjs`、`packages/theme-core/theme.mjs`。实机逐组隔离发现输入框判断未引起逐表重算。常驻版改用局部结构标记和共享尺寸监听，保留独立预览的容器查询。表体上边框在行上判断相邻关系，保留原选择器权重。合并新增子树查找，忽略无关菜单角色和焦点变化。
- 修改 `tests/core.test.mjs`、`tests/css-performance.mjs`、`tests/layout.mjs`、`tests/performance.mjs`、`docs/testing.md`。覆盖宽度临界值、列数、表头、多个表体、边框优先级、输入框复用及卸载。连续变宽三次，单表与 20 张表均重算 3 次。
- 已测试。核心 21 项、Rust 常规 15 项、格式、Clippy、8 组静默 UI、安装器构建与交付校验通过。两次比对 425 个元素，所查几何及样式均一致。
- 实机窗口被遮挡，三组均临时模拟页面焦点并核对连续帧。候选版单独运行时停用正式版追踪，每组 30 次 Hover、6 次预热后返回。中位数按正式版、候选版、基础主题顺序分别为 56.6 / 52.6 / 49.65 ms 和 661.5 / 617.5 / 574.5 ms。相对基础主题多 5.9% 和 7.5%，未达到 5% 目标。已还原草墨石砚与原配置，正式服务未替换或重启。

## 2026-12-26 12:01 优化 Markdown 相邻块排版与设置返回

- 原因：设置切换时，正文相邻选择器会增加样式重算，工具栏、文件行和面板监听还会检查无关区域。
- 新增 `apps/theme/src/replies.mjs`，修改 `apps/theme/src/{structure.mjs,panel.mjs,service.rs}`。按回答局部更新相邻块标记，限制工具栏、文件行及设置挂载检查，处理复用、移除和退出清理。
- 修改 `packages/theme-core/{reply-layout.mjs,theme.mjs,file-labels.mjs}`。常驻样式读取局部标记，保留选择器权重、独立预览、局部主题和用户样式。
- 新增 `tests/css-performance.mjs`，修改 `tests/{core.test.mjs,frontend-ui.mjs,layout.mjs,performance.mjs,service-ui.mjs}`、`docs/testing.md`。检查新增高开销选择器、流式更新与重排、历史消息隔离及清理。外观分组曾因快速切换未观察到首次保存，单组复跑通过，已增加首次保存确认。
- 已测试：核心 21 项、Rust 常规 15 项、格式检查、Clippy、静默 UI 8 组、x64 打包和安装包内容校验通过。实机使用正式进程加临时样式与局部监听，切换后首次返回单列。常规设置返回各 4 次，中位数由 564.5 ms 降至 491 ms，基础主题 431.5 ms。样式重算由 296.5 ms 降至 244 ms，菜单响应约 40 ms。两轮各 246 个元素的关键样式与几何相同。已还原原主题与配置，未替换或重启正式服务。

## 2026-12-26 11:22 修改 · 优化菜单悬停与设置返回

- 原因：窗口底板、目录留白、工具栏及变更卡片的结构选择器在焦点和内容变化时反复引发大范围样式重算。
- 修改 `apps/theme/build.rs`、`apps/theme/src/{catalog.rs,service.rs,panel.mjs}`，新增 `apps/theme/src/structure.mjs`。常驻面板按结构变化更新标记，切回基础主题或卸载面板时撤销。
- 修改 `packages/theme-core/{theme.mjs,file-labels.mjs,src/theme.rs}`。内置与导入主题按面板模式编译，独立预览、主题包和用户自定义 CSS 仍沿用原规则。
- 新增 `tests/performance.mjs`，修改 `tests/{core.test.mjs,corner.mjs,service-ui.mjs,ui.mjs}`、`docs/testing.md`，覆盖长会话菜单、移除设置、动态标记、清理与圆角像素对照。
- 已测试：Rust 常规 15 项、格式检查、Clippy、核心 20 项、静默 UI 8 组、x64 构建及安装包内容校验通过。沙箱内回环端口归属查询受限，沙箱外单测及完整回归通过。
- 实机临时加载候选样式及监听，草墨石砚、宽模式同窗口交叉测量。菜单移动至下一帧回调中位数从 207.35 ms 降至 36.95、36.22 ms（每轮 18 次），设置返回均值从 762.3 ms 降至 495.7 ms（各 3 次）。暂停样式对照为 28.91、388.5 ms。仍略高于建议目标 35、450 ms。两轮各抽查 79 个元素的关键样式与几何，差异为零。已恢复原样式，未重启或更新正式服务。

## 2026-12-26 10:17 · 重构 · 独立开发、构建与交付

- 从原仓库 `afd3d0f` 拆分 `apps/theme/`、`packages/theme-core/`、`tests/` 与资源。保留 Windows 主题服务、安装器、设置面板和主题导入。以 `tests/fixtures/client.html` 取代跨项目预览页面依赖，单独验证安装器。
- 通过 `scripts/export-core.ps1` 提供经过版本控制的核心、协议、字体和许可快照。
- 拆分 `Cargo.toml`、`Cargo.lock`、`scripts/package.ps1`、`.github/workflows/windows.yml` 与开发文档，解除相邻仓库和另一产品交付物的依赖。
- 已测试。Windows x64 本地 Rust 15 项、Node 19 项、格式检查、Clippy、静默 UI 7 组和独立打包校验通过。Studio 导出与 Theme 导入、更新、重载、移除联测通过。未运行远端工作流。
