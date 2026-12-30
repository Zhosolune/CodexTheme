# Windows UI 测试

在仓库根目录执行。默认静默，开发时先验证受影响的分组，失败后优先复跑输出的重试命令。功能完成、重要重构完成或发布前运行完整回归。不要为了排查普通失败切换到用户的工作室、客户端或正在运行的主题服务。

## 常用命令

| 命令 | 检查范围 | 使用的进程 |
| --- | --- | --- |
| `node --test tests/core.test.mjs` | 核心规则与纯逻辑 | Node |
| `node tests/ui.mjs --suite layout` | 对话目录与预览配色、Markdown、回答排版、工具栏遮挡 | 无头 Edge |
| `node tests/ui.mjs --suite preview` | 预览页、滚动、交互与视觉布局 | 无头 Edge |
| `node tests/ui.mjs --suite corner` | 不同主题与缩放下的圆角 | 无头 Edge |
| `node tests/ui.mjs --suite width` | 对话宽度、目录留白、缩放、恢复 | 无头 Edge 和测试服务 |
| `node tests/ui.mjs --suite appearance` | 外观布局、官方配置隔离和切换 | 无头 Edge 和测试服务 |
| `node tests/ui.mjs --suite fonts` | 字体选择、实际加载及持久化 | 无头 Edge 和测试服务 |
| `node tests/ui.mjs --suite service` | 注入范围、文件列表、导入和撤销 | 无头 Edge 和测试服务 |
| `node tests/ui.mjs --suite performance` | 动态结构标记、长会话菜单响应、设置关闭与清理、跨世界样式与清单回放 | 无头 Edge 和测试服务 |
| `node tests/ui.mjs` | 本仓库全部常规组 | 无头 Edge 和测试服务各一次 |

只有人工观察时才加 `--headed`，例如 `node tests/ui.mjs --suite width --headed`。普通失败不会自动切换为可见模式。

### 安装与诊断

- 首页覆盖已安装服务、管理器或安装包、最新正式版的比较，区分同版、本机较新、缓存过期、查询失败、无可信更新包及在线与离线版本同时可用。核对设置页返回、确认页固定目标与取消操作。隔离桌面使用模拟旧版安装记录从首页进入升级确认后取消，验证版本保持不变。版本缓存测试需要支持原子重命名的临时目录。

- 管理窗口测试还对比鼠标与键盘返回时的焦点像素，核对本机、安装包或管理器、最新正式版及查询失败的显示。六类帮助逐一验证换行、翻页、滚轮、滑块拖动及短文隐藏滑块。临时数据库检查时间戳、历史上限和损坏文件保护。隔离桌面测试从安装包和管理器分别打开「关于软件」，并在管理器中读回安装包保存的诊断记录，不发起真实更新查询。

- `cargo test --locked -p codex-theme --lib gui::` 用内存画布检查 100%、125%、150%、200% 缩放的布局、主标题字重、状态图形与开关的过渡像素，以及文字和图标的彩边。核对已连接、等待、连接提示及停服状态的图形和文字，确保旧连接记录与重启提示不会覆盖真实状态。隐藏窗口验证设置行的点击范围、可访问名称、保存时禁用和按钮路由。另核对安装包、管理器、有无备份时的维护入口、确认与返回路径。测试使用模拟状态，不读取实际主题库。
- 打包后运行 `cargo test --locked -p codex-theme --bin CodexTheme-Setup isolated_manager_windows -- --ignored`。在独立不可见桌面使用安装包、管理器和服务的临时副本，关闭原版联动与自动检查。核对帮助、设置和取消卸载，再从管理器启动服务，关窗后用安装包和管理器分别查看状态、运行诊断。每次关窗后检查服务仍持锁、会话标识不变、无管理或托盘窗口。确认停服后重开仍为已停止，启用记录保留。最后通过临时 CLI 执行 `start --json`，确认服务持锁期间就能读完输出并收到退出码。只启停测试目录内的服务，不写入系统入口。
- `cargo test --locked -p codex-theme --lib volatile_login -- --ignored` 还会将命令行 PATH、卸载记录和登录项绑定到随机易失键，并把管理入口限定在临时目录。使用模拟程序文件测试完整版安装、修复、切换模式、冲突撤销、卸载与个人数据保留。
- `verify_delivery` 还会在临时目录调用打包的 CLI 卸载仅服务副本，验证命令程序自行删除及个人配置保留。需能只读核对当前用户登录项，随机路径不匹配真实服务。安装包只在同目录服务和安装标记齐全时调用。卸载后用临时目录下重新放置的 CLI 检查重复卸载，避免安装包改用注册表登记位置。

- `cargo test --locked -p codex-theme --lib verify_suspended_alias -- --ignored --nocapture` 走正式联动的候选进程创建和核验流程，仅回收本轮挂起进程。另用 `cargo test --locked -p codex-theme --lib real_alias_shortcuts -- --ignored` 在临时目录验证指向真实商店版本的六个旧入口、过期路径、AppsFolder 原件、回滚与还原，不触及现有快捷方式。
- `cargo test --locked -p codex-theme --bin CodexThemeService isolated_store_updater -- --ignored --nocapture` 通过官方别名启动独立、未登录的联网实例，等待宿主的后台更新检查，最长 360 秒。只汇总本轮更新器事件和官方清单响应，临时网络日志随目录清理。该项不触发手动安装或重启。清单 HTTP 成功表示更新器已发出请求并收到响应，是否有可用更新以明确的检查结果为准。
- `cargo test --locked -p codex-theme launch` 同时验证独立检测线程、含空格的无参数完整路径、快速退出重开、短时重开保护及安装锁竞争。
- `cargo test --locked -p codex-theme --bin CodexThemeService isolated_store_port -- --ignored --nocapture` 通过官方别名启动三轮 Store 版测试实例。每轮使用不可见桌面、独立配置、临时 CODEX_HOME 和独立 Windows 作业。用正式逻辑核验包身份并按主进程发现动态端口，仅在测试中读取本轮 `DevToolsActivePort` 交叉比对。用正式服务应用内置主题，验证实际计算样式及 theme 模式后恢复。联网测试也会在更新检查期间保持并复核样式。无法创建独立桌面时停止，测试结束回收进程树和临时目录。输入法等进程仍占用临时文件时，清理最多重试 210 秒，不主动关闭外部进程。
- `cargo test --locked -p codex-theme --lib isolated_start_menu_handoff -- --ignored --nocapture` 占住旧端口，运行 30 轮，每轮只处理测试创建的两个挂起的真实商店进程，检查进程识别、模拟枚举中断、接力判定、动态参数和包身份。模拟外壳来源和父子关系，候选进程不恢复执行。首轮会报告注册路径与进程映像路径是否不同。在通过目录联接跨盘安装的机器上，确认输出为 `true`，并核对无参数启动通过、额外参数被拒绝、已有普通主窗口返回 `MAIN_BUSY`。实际开始菜单点击及默认配置的单实例行为仍按下方独立用户流程测试。
- `cargo test --locked -p codex-theme --lib windows::launch` 检查无参数启动、旧实例、独立配置、渲染进程、来源、开关和端口。仅用测试进程自身启动的子进程验证退出和重开，禁止对日常客户端进行冷启动实验。
- `cargo test --locked -p codex-theme --lib windows::` 还覆盖原生命令行读取、返回范围校验、快速重开、分段时限及最近判定。仅在明确需要诊断已有普通窗口时，执行 `cargo test --locked -p codex-theme --lib windows::launch::tests::measure_shell_snapshot -- --ignored --nocapture` 只读测量五轮进程树核验，预期因渲染或工作进程已存在而跳过。此项不连接调试端口，不执行重启。
- 另在独立 Windows 测试用户下核对原版入口。新安装前后对比桌面、开始菜单、任务栏和启动文件夹的原有快捷方式、图标及文件时间，确认只增加本用户 Run 登录命令。新安装默认启用联动。完全退出后分别从开始菜单、原版桌面、任务栏和搜索打开，核对 `verify` 的 mode 为 theme、默认配置及单个主实例。记录每种入口的成功次数、最近冷启动判定与耗时。重点覆盖登录后立即打开、快速重开、高负载、托盘已有窗口和协议启动，已有会话不能被终止。
- 独立用户升级测试同时覆盖完整安装器、旧更新器、旧版回退后再升级。确认旧版备份逐项还原，删除过的入口不再出现，已改动的入口保留，旧登录链接只在归属匹配时删除。关闭联动后修复，确认设置仍关闭。卸载后核对仅本安装的 Run 项移除，不影响其他程序。

- `cargo test --locked -p codex-theme --lib` 在临时目录验证旧固定端口和动态端口入口、专用链接、损坏备份、只读文件、用户改动、锁竞争、延后迁移和事务撤销。登录项命令长度及路径测试不写注册表。
- `cargo test --locked -p codex-theme --lib volatile_login -- --ignored` 需要创建临时注册表键的权限。每个测试只使用 HKCU 软件分支下随机命名的易失测试键，验证实际注册表读写、冲突保护、修复、回滚、关闭设置和卸载，退出时删除测试键。不要使用真实 Run 项测试。
- `cargo test --locked -p codex-theme --lib deployment::` 用微型安装包覆盖新装、旧版就地维护、注册失败、连续更新、修复、失败恢复、主动回退和个人文件保护。`cargo test --locked -p codex-theme --lib release::` 用内存中的 GitHub 响应和资产检查正式版筛选、宿主策略、下载失败、来源与摘要、路径白名单和字体复用。HTTP 跳转策略另见 `https::`。
- 打包后执行 `cargo test --locked -p codex-theme verify_delivery -- --ignored`。检查实际 EXE 内嵌文件、备份与还原、在线分包的首次加载和字体复用，还在隔离目录调用发布版 JSON 命令，验证开关、参数错误、缺失备份和更新源配置。测试不注册入口，不启动真实常驻服务，不访问 GitHub。
- `node tests/ui.mjs --suite service` 在独立 Edge 中启动测试服务，由另一个测试进程运行正式的只读窗口探针。分别核对主题已应用、样式被禁用、移除主题后回到官方外观，另检查不匹配端口被拒绝。只在测试编译时允许显式指定该测试页与进程。
- 该分组还核对启动验活的会话和版本、离线面板、模拟更新说明纯文本、未知宿主提示、个人样式进入安全模式和重载后的恢复。测试编译的面板禁用真实网络。实际发布前另在全新 Windows 用户下手工测试安装、升级、回退和卸载，使用已配置的测试仓库验证真实 GitHub 下载。

### 样式性能与排版兼容

- 核心组和性能组分别检查内置主题、单项排版及真实服务生成的常驻样式。新增 `:has()`、`:nth-*` 或 `:empty` 时，先检查能否改为局部标记或正向选择器。确需保留时先复测长会话，再更新 `tests/css-performance.mjs` 的允许条件。独立预览和用户自定义 CSS 不受此检查限制。
- 排版组将常驻样式与独立预览逐项对照，检查初次挂载、流式插入、列表嵌套、块类型变更、跨消息移动和移除后的尺寸、间距与标记清理。
- 文件图标按 Symbols 标识在当前页面内复用 SVG。排版组以直接加载内置 SVG 的 16px 图片为参照，逐像素比较独立预览、变更行和正文两种坐标系，核对图标列与文字中线。性能组在 40 轮会话中插入 200 个同类型文件链接，核对共享引用、改名、原生图标重建、点击、文本和退出主题清理。
- 表格网格线按行判断表头与表体的相邻关系。排版组覆盖没有表头、多个表体及自定义同权重边框。常驻版通过局部监听维护输入框内层与表格工具栏标记，独立预览仍使用 CSS 容器查询。
- 性能组核对表格内容宽度跨过 560 px、动态增删第五列、工具栏和输入框复用、无关变化不重复写入及卸载清理。对 1 张和 20 张表分别连续改变三次宽度，读取 Edge 的 `RecalcStyleCount` 增量，多表最多额外 5 次，避免每张表单独触发重算。禁止回退到通配子节点上的表头相邻判断。
- 性能组额外复制 40 轮会话，检查菜单和流式文本变化不会触发全页文件行查询或改写历史回答。15 次菜单同步样式计算中位数应低于 16.7 ms，移除设置并读取布局应低于 100 ms。这些指标不含客户端路由、网络及显示器出帧耗时。
- 经授权做实机对照时，在同一窗口、会话、主题、宽度下交叉测试。分别记录鼠标移动到下一帧回调、从常规设置点击返回到主界面恢复的耗时。主题切换后首次加载单列，核对测试前后主题和配置一致。
- 实机记录窗口可见性、连续帧间隔和焦点模拟状态。模拟焦点时单列结果，不与自然前台耗时合并。分别比较重算次数、重算时长与完整交互耗时，按同轮基础主题的中位数计算额外开销。

## 持久 CDP 阶段 0 专项

按顺序单独执行。各入口都只使用本轮测试进程和独立数据。普通性能组执行确定性校验，耗时对照单独运行，不以绝对耗时判断普通回归是否通过。

| 入口 | 采集范围 |
|---|---|
| `node tests/stage-zero.mjs` | 无头 Edge、内置主题 4，验证协议、隔离世界、跨世界样式与字体、断线重连、注册与撤销后重载、合成消息 |
| `node tests/stage-zero.mjs --timing <新文件.json> --fonts <另一新文件.json>` | 两个参数可单独指定。分别输出 A～D 正式批次和两款更纱字体的分块对照。目标文件须不存在 |
| `cargo test --offline --locked -p codex-theme --bin CodexThemeService isolated_store_stage_zero -- --ignored --nocapture` | 在独立桌面使用离线 Store 测试窗口。可通过环境变量 `THEME_STAGE_ZERO_REPORT`、`THEME_FONT_REPORT` 分别指定本轮全新报告的绝对路径。由 Rust 入口核实实例，再通过匿名管道指定文档 |
| `node tests/connection-baseline.mjs` | 外观页和空闲各稳定 4 秒再测 600 秒。加 `--quick` 缩短为各 12 秒，仅用于验证入口 |
| `node tests/window-latency.mjs` | 两窗预热 4 次，再交替点击 100 次。计时从自动化发起点击到另一窗口样式和磁盘记录分别可见，含点击调度与 10 ms 采样误差 |
| `node tests/service-handoff.mjs` | 只终止驱动亲自启动的测试子进程。分开测量首次、正常退出、异常退出与无推送恢复，检查连续异常和陌生归属 |

回放使用专用随机事件名和合成数据，不向桌面业务入口注入消息。每个宿主分别预热并轮换顺序，按同场景、同轮配对。报告只含版本、窗口环境、场景、批次与汇总指标，遇到失败保留失败批次并使入口失败。使用本轮专属目录存放报告，结束后按需归档脱敏汇总，删除本轮临时文件并清理测试环境变量。

连接计数只覆盖测试服务的页面枚举和控制请求，字节数为 WebSocket 应用载荷，不含 HTTP、帧头、独立诊断进程及自动化。字体试验使用 Node 驱动，每批传输后模拟一次续期与颜色更新，抽样驱动工作集、渲染器 JS 堆和底层缓冲。服务 CPU、实际进程峰值和双窗控制延迟须在正式 Rust 路径另测。原生清单验证仅在有独立测试身份和固定无敏感任务时执行。

## 持久 CDP 正式路径

- `node tests/service-wake.mjs` 用单个隔离 Edge 顺序启动 5 次临时服务，各测 4 次外部自动检查标记、4 次安全模式变化和一次正常退出。开关从文件操作开始计时，以 5 ms 间隔读取面板状态或正式样式，停服计到进程退出，并验证样式撤销。测试服务不联网。对照旧版时将同一脚本复制到独立导出的旧版测试目录。
- `connection-baseline.mjs` 的 `localTimeouts` 与 `localSignals` 是测试服务主循环的多对象等待超时与信号返回次数。稳定单窗按 6 秒续期加一次边界余量检查超时次数。已置位的事件可以立即返回，两列均不能替代内核 ReadyThread 统计。
- `cargo test --locked --offline -p codex-theme --bin CodexThemeService -- cdp::hub controls:: wake:: launch_watch` 检查目录重新布防、后台线程和子进程退出、连接断开、收件通知及启动事件。确认期限另跑下方 `--expiry` 用例。

- `node tests/window-import.mjs` 在两窗和后来打开的第三窗检查导入占用、用户取消、离开设置、关闭窗口、依次导入、更新、移除及重启后的状态。加 `--expiry` 等待正式的 120 秒确认有效期结束。
- `cargo test --locked -p codex-theme --bin CodexThemeService silent_peer_timeout -- --ignored --nocapture` 通过独立回环对端只读 Ping、保持连接但不回复，等待服务关闭后重新建连。
- `cargo test --locked -p codex-theme --bin CodexThemeService isolated_store_recovery -- --ignored --nocapture` 在本轮独立 Store 窗口中断开测试连接，分别测量旧表仍在与已自清时的重新接管。
- `cargo test --locked -p codex-theme --bin CodexThemeService isolated_store_watch -- --ignored --nocapture` 驱动完整常驻循环，每两秒另用独立探针检查。仅连接本轮已核验动态端口的测试进程。环境变量 `THEME_STORE_OBSERVE_SECONDS` 接受 10～240，默认 15。用例自身不触发睡眠。实测整机睡眠前须取得授权并安排唤醒，确认探针就绪后再睡眠。结合 Windows 系统事件 42、107 和电源故障排除事件 1 核对电源状态与调度间隔。
- `cargo test --locked -p codex-theme --lib volatile_delivery_services -- --ignored --nocapture` 需要 `dist/v0.6.0/` 和当前 `dist/` 的已核验 x64 发行文件。使用临时目录与易失用户键执行仅服务安装、真实进程启动、升级、回退、再升级与卸载。测试副本关闭原版联动，检查启动命令、持锁与状态，不执行注销登录。
- `node tests/session-churn.mjs` 反复新建和关闭 20 个受管窗口，检查导航离开、返回与单页冻结后恢复。只冻结测试页，整机休眠另行验证。
- 运行 `cargo test --offline --locked -p codex-theme --bin CodexThemeService cdp::hub` 验证回环模拟服务器。测试需要查询本机监听表的权限。
- Edge 和 Store 均走同一条持久连接。依次运行 `node tests/ui.mjs --suite service`、`node tests/ui.mjs` 和 `node tests/connection-baseline.mjs --quick`。采样检查初始 Hub 握手恰好一次、采样期间不再枚举或握手，独立诊断仍须成功。正式对照去掉 `--quick`。旧路径基线见提交 `4558db8`。
- 依次运行 `node tests/hub-events.mjs`、`node tests/window-latency.mjs` 和 `node tests/font-controls.mjs`。覆盖并发字段合并、写盘失败恢复、100 次双窗操作和两款更纱冷加载期间连续切换、进入安全模式、旧字体撤销。
- 运行 `node tests/preload.mjs` 核对两种主题各 20 次首帧、同表接管和退出清理。`node tests/card-pilot.mjs` 保留早期最小渲染与共享标记对照。
- 独立设置页使用 `node tests/settings-navigation.mjs`。在 540～2560 px 窗宽验证居中、滚动和键盘导航，比较关闭增强前后的列表、表格、文件图标和图表变量。测试服务将全局配置固定到本轮临时目录的 `.local/resident/codex-test`，验证工具及偏好写入、安全模式和重挂恢复。加 `--preview` 会用夹具刷新 `docs/images/settings-page.png`。原 `appearance` 分组继续覆盖没有独立入口时的内嵌面板。
- 正式清单回归使用 `node tests/plan-service.mjs`。单窗无头 Edge 驱动面板开关、正式消息、键盘折叠、终态和撤回。分别验证新页面从本地数据库恢复、同页停服再启动和显式重启。核对原生步骤与浮层、旋转角度、减少动态效果及文件统计。归档后核对「用时」与清单并排、独立展开、键盘焦点、入口消失和重建、关闭及恢复。重启时逐帧检查原卡片和动画对象、官方入口及浮层，验证交接期间的历史读写、关闭清单及无人接管时的 20 秒自清。冷恢复时步骤不符、存在更晚的回复、匹配不唯一或步骤栏被撤销时保留待确认状态。命令不连接日常客户端。以下阶段性脚本保留作已有场景的回放对照。
- 运行 `node tests/plan-trial.mjs` 在独立无头 Edge 三窗回放第一阶段的匿名事件顺序，检查预过滤、快照、终态、容量、同文档重连、单侧丢续期和失联自清。仅该命令显式启用试验和断连注入。含两次真实的 20 秒期限等待，无需登录，不生成卡片。调度对照见[第二阶段实测](plans/动态任务清单-第二阶段验证.md)。
- 加 `--batch` 对同一套三窗场景启用合批续期。另跑 `node tests/plan-trial.mjs --batch --faults`，检查同窗逆序、不同窗口分别缺少一侧应答、迟到结果、健康窗口续期和主题通道稳定。故障模式只为该命令开启，切勿用于正常计时。
- 单服务扩展性用 `node tests/plan-scaling.mjs --mode batch --windows 5 --quick`。窗口数可选 1、3、5，模式可选 `base`（关闭试验）、`serial`（串行）、`batch`（合批）。去掉 `--quick` 后测一段外观页和三段空闲，每段稳定 4 秒再测 120 秒。加 `--sync` 时输出 `READY` 和本次测试服务 PID，等待标准输入 `go` 统一起跑。驱动只输出管道计数与时间戳，内核 ETW 另行启动。对照旧版本时将同一脚本放到对应临时导出的 `tests/`，各用独立构建目录，详见[合批续期验证](plans/动态任务清单-第二阶段合批续期验证.md)。
- 异步确认用 `node tests/plan-trial.mjs --async` 和 `node tests/plan-trial.mjs --async --faults`。扩展性脚本另支持 `--mode async`。这些模式共用原合批发送、6 秒续期及 20 秒失联期限。
- 异常控制延迟使用 `node tests/plan-control.mjs --mode async --offset 250`。改用 `--mode sync` 对照同步合批。偏移可选 250、1500、3000 毫秒，加 `--isolated` 改为挂起隔离侧应答，`--paired` 互换关闭与销毁对象，`--barrier` 等待标准输入 `go` 后开始。三窗脚本只改本轮独立目录的标记文件，正常模式最后会关闭测试服务。不要将故障计数混入无故障空闲区间。详见[异常控制延迟验证](plans/动态任务清单-第二阶段异常控制延迟验证.md)。
- 第三阶段用 `node tests/plan-trial.mjs --cards` 在隔离 Edge 复用三窗回放，自动采用异步合批，验证定位、同帧合并、折叠、虚拟回收、滚动和清理。用 `node tests/plan-render.mjs --quick` 快速检查计量，去掉 `--quick` 测 20 轮，另加 `--raw` 输出逐轮数据。ETW 的 A/D/E 三组分别给单窗 `plan-scaling.mjs` 加 `--mode base --timeline`、`--mode async --timeline` 和 `--mode async --cards`。详见[第三阶段实测](plans/动态任务清单-第三阶段验证.md)。
- 第四阶段用 `node tests/plan-windows.mjs` 在独立无头 Edge 验证跨会话、独立折叠、晚进入、列表整体替换、后台恢复与卡片重挂。无需登录。真实 Store 的隐藏列表与整条列表销毁分开记录，详见[第四阶段多窗口验证](plans/动态任务清单-第四阶段验证.md)。
- 第五阶段先运行 `cargo test --locked -p codex-theme --bin CodexThemeService history::`，复用正式 SQLite 模块并验证锁冲突和损坏保护。再运行 `node tests/plan-history.mjs --measure`。两个独立无头 Edge 依次启动，自动中断本轮持有未提交事务的测试子进程。去掉 `--measure` 跳过容量和耗时测试。所有数据库都在测试根下的 `.local/data/`，无需登录。单窗空闲对照用 `node tests/plan-scaling.mjs --mode async --windows 1 --cards`，历史组另加 `--history`。详见[第五阶段持久化验证](plans/动态任务清单-第五阶段持久化验证.md)。

- 跨版验证需要先将 v0.5.0 的安装包及更新资源保存在 `dist/v0.5.0/`，再构建当前包。运行 `cargo test --locked -p codex-theme --lib isolated_delivery_upgrade -- --ignored`。临时目录使用实际发行文件，模拟最终注册和验活超时，不启动已安装的服务。
- 运行 `cargo test --offline --locked -p codex-theme --bin CodexThemeService isolated_store_hub -- --ignored --nocapture` 验证离线 Store。首次核实进程、包身份、监听和文档后，正式挂载和撤销均走 Hub，诊断使用独立只读连接。

## 环境与排查

- 需要 Windows、Node.js 24 或更高版本、Playwright 和本机 Edge。优先读 `PLAYWRIGHT_PATH` 指向的 Playwright 模块，否则尝试项目依赖及 Codex 自带运行时。
- 原生组需要 README 所列 MSVC、Windows SDK 和 Rust 工具链。请用预先安装的 Playwright，或用 `npm install --no-save --package-lock=false playwright` 安装本地测试依赖。测试仅离线构建本轮使用的测试程序。缺少依赖时先执行 `cargo fetch --locked`。同一工作树内按顺序执行 Cargo、UI 和打包命令，避免 Windows 链接器覆盖运行中的测试程序。出现 LNK1104 时先等上一轮结束。
- 查看组名、阶段耗时、异常和重试命令。启动超时时检查 WebView2、Edge 及本机回环连接是否可用。无需手工指定端口，也不要接入已登录的客户端。失败后请保留报错，遇到清理错误只核对本轮输出的临时目录，不按名称批量结束进程或删除文件。
- 核查桌面干扰时，用 PowerShell 7 执行 `pwsh -NoProfile -File tests/desktop-check.ps1 --suite width`，省去分组即检查完整回归。脚本用 Windows 作业对象限定测试进程树，监听显示和前台事件，并每隔约 25 ms 枚举顶层窗口。静默时出现可见窗口、取得前台或退出后仍有进程都会失败。零面积句柄及 Tao 接收绘制事件的透明工具窗单列，任何前台事件均计入。

## 隔离方式

服务只连接本轮无头 Edge 的独立回环端口和带标记的本地测试页 `tests/fixtures/client.html`。服务测试默认用本仓库的真实打包器生成样本，不依赖工作室。

正常完成、异常、超时及可捕获中断共用清理路径。会核对调试端口是否仍在监听并删除本轮目录。强制断电等情况下清理可能无法执行。

## 跨版本验证

在本仓库导入工作室测试组生成的样本，检查导入、更新、排版、重载、移除和测试主题库隔离。

```powershell
node tests/ui.mjs --suite service --import-fixture "$env:TEMP\studio-v1.cdtheme"
```

在 Studio 使用 `--export-fixture`，再把同一个文件交给 Theme 的 `--import-fixture`。这是可选联测，不依赖另一产品的源码目录或运行实例。请使用本轮专属路径，测试完成后清理样本。
