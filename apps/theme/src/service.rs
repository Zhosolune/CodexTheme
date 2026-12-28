use crate::{
    Result, cdp, storage,
    target::Target,
    windows::{self, Instance},
};
use crate::{catalog::Catalog, controls::Controls};
use codex_theme::{registration, release};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    sync::{LazyLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(test)]
mod bridge;
#[cfg(test)]
mod handoff;
#[cfg(test)]
pub(crate) mod managed;

const PANEL: &str = include_str!("panel.mjs");
const STRUCTURE: &str = include_str!("structure.mjs");
const REPLIES: &str = include_str!("replies.mjs");
const GALLERY: &str = include_str!("../../../packages/theme-core/gallery.mjs");
const FILE_LABELS: &str = include_str!("../../../packages/theme-core/file-labels.mjs");

const BUILTINS: &str = include_str!(concat!(env!("OUT_DIR"), "/builtins.json"));

// 官方和内置选项仅按固定编号识别，个人主题由独立的目录校验。
fn valid(id: &str) -> bool {
    // 只从已编译的清单提取编号，不让列表重排改变用户的选择。
    #[derive(Deserialize)]
    struct Entry {
        id: String,
    }
    static IDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
        serde_json::from_str::<Vec<Entry>>(BUILTINS)
            .expect("内置主题清单无效")
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    });
    IDS.contains(id)
}

// 字体按预设保存，对话宽度由所有 Codex Theme 配色共用。官方设置由客户端保存。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fonts {
    ui: String,
    body: String,
    code: String,
}

impl Fonts {
    fn valid(&self) -> bool {
        let text = |id: &str| {
            matches!(
                id,
                "sarasa" | "yahei" | "segoe" | "serif" | "song" | "inter" | "google"
            )
        };
        text(&self.ui)
            && text(&self.body)
            && matches!(
                self.code.as_str(),
                "mono" | "slab" | "consolas" | "cascadia" | "googleCode"
            )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WidthMode {
    Narrow,
    #[default]
    Default,
    Wide,
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConversationWidth {
    mode: WidthMode,
}

impl ConversationWidth {
    // 仅从旧配置迁移像素值。自定义宽度就近匹配 640、客户端默认 736 或 960。
    fn from_legacy(value: serde_json::Value) -> Option<Self> {
        let pixels = value.get("pixels")?.as_u64()?;
        if !(480..=3840).contains(&pixels) {
            return None;
        }
        let mode = match value.get("mode")?.as_str()? {
            "custom" if pixels < 688 => WidthMode::Narrow,
            "custom" if pixels > 848 => WidthMode::Wide,
            "custom" | "default" => WidthMode::Default,
            "wide" => WidthMode::Wide,
            "full" => WidthMode::Full,
            _ => return None,
        };
        Some(Self { mode })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    choice: String,
    last: String,
    fonts: BTreeMap<String, Fonts>,
    #[serde(default, rename = "conversationWidth")]
    conversation_width: ConversationWidth,
}

impl Selection {
    // 旧配置缺少宽度时使用默认值。仅磁盘上的宽度项损坏时，仍保留主题与字体。
    fn from_disk(raw: &str) -> Option<Self> {
        if let Ok(saved) = serde_json::from_str::<Self>(raw) {
            return Some(saved);
        }
        let mut value = serde_json::from_str::<serde_json::Value>(raw).ok()?;
        let old = value.as_object_mut()?.remove("conversationWidth")?;
        let mut saved: Self = serde_json::from_value(value).ok()?;
        saved.conversation_width = ConversationWidth::from_legacy(old).unwrap_or_default();
        Some(saved)
    }

    fn valid(&self, catalog: &Catalog) -> bool {
        let valid = |id: &str| valid(id) || catalog.contains(id);
        let preset = |id: &str| id != "native" && valid(id);
        valid(&self.choice)
            && preset(&self.last)
            && (self.choice == "native" || self.choice == self.last)
            && self
                .fonts
                .iter()
                .all(|(id, fonts)| preset(id) && fonts.valid())
    }
}

// 兼容原来只存编号的 choice 文件。首次启用仍保留官方外观。
fn selection(dir: &Path, catalog: &Catalog) -> Selection {
    let raw = fs::read_to_string(dir.join("choice")).unwrap_or_default();
    if let Some(mut saved) = Selection::from_disk(&raw) {
        saved
            .fonts
            .retain(|id, _| valid(id) || catalog.contains(id));
        if saved.valid(catalog) {
            return saved;
        }
    }
    let choice = if valid(&raw) { raw.as_str() } else { "native" };
    Selection {
        choice: choice.into(),
        last: if choice == "native" { "4" } else { choice }.into(),
        fonts: BTreeMap::new(),
        conversation_width: ConversationWidth::default(),
    }
}

fn font_data(id: &str) -> Option<String> {
    #[cfg(test)]
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    #[cfg(not(test))]
    let root = std::env::current_exe().ok()?.parent()?.to_owned();
    theme_core::font_data(&root, id)
}

// 每次只向请求该字体的受管窗口发一份资源。本机字体可用时不传输任何字节。
fn supply_font(instance: &Instance, id: &str, owner: &str, font: &str) {
    let data = font_data(font);
    let request = format!(
        "(()=>{{const sheet=window[Symbol.for('local.codex.theme.studio.sheet')];
        if(sheet?.owner==={})sheet.panel?.receiveFont({},{});}})()",
        json!(owner),
        json!(font),
        json!(data)
    );
    let _ = cdp::send(instance, &[id.to_string()], request, false);
}

// 开发期两条路径复用相同的面板与状态交换，单次运行只选择一个实现。
trait Channel {
    fn catalog(&mut self, _ids: &[String], _owner: &str, entries: Vec<&Value>) -> Result<String> {
        Ok(format!("{BUILTINS}.concat({})", json!(entries)))
    }
    fn send(&mut self, ids: &[String], expression: String) -> Result<Vec<Result<Value>>>;
    fn font(&mut self, id: &str, owner: &str, font: &str);
}

impl Channel for &Instance {
    fn send(&mut self, ids: &[String], expression: String) -> Result<Vec<Result<Value>>> {
        cdp::send(self, ids, expression, false)
    }
    fn font(&mut self, id: &str, owner: &str, font: &str) {
        supply_font(self, id, owner, font);
    }
}

fn apply(
    mut instance: &Instance,
    ids: &[String],
    owner: &str,
    dir: &Path,
    catalog: &mut Catalog,
    controls: &mut Controls,
) -> Result<bool> {
    exchange(&mut instance, ids, owner, dir, catalog, controls)
}

// 空样式仅用于建立和续期独占的样式表。预设由页面就地切换，续期不重置当前样式。
fn exchange(
    channel: &mut impl Channel,
    ids: &[String],
    owner: &str,
    dir: &Path,
    catalog: &mut Catalog,
    controls: &mut Controls,
) -> Result<bool> {
    // 安全模式绕过个人配置解析，始终展示未定制的官方外观。
    let selected = if controls.safe {
        Selection {
            choice: "native".into(),
            last: "4".into(),
            fonts: BTreeMap::new(),
            conversation_width: ConversationWidth::default(),
        }
    } else {
        selection(dir, catalog)
    };
    let settings = controls.view(dir);
    let update = cdp::expression(owner);
    let request = format!(
        "(()=>{{const result={update};if(!result?.active)return result;
        const sheet=window[Symbol.for('local.codex.theme.studio.sheet')];
        if(sheet.panel&&sheet.panel.revision!=={}){{sheet.panel.dispose();delete sheet.panel;}}
        return sheet.panel?.refresh({},{settings})??{{missing:true}};}})()",
        catalog.revision,
        json!(selected)
    );
    let mut replies = channel.send(ids, request)?;
    // 只为新窗口和重载后的页面发送完整主题，常规轮询不重复传输 CSS。
    let missing: Vec<_> = ids
        .iter()
        .zip(&replies)
        .filter(|(_, item)| item.as_ref().is_ok_and(|v| v["missing"] == true))
        .map(|(id, _)| id.clone())
        .collect();
    if !missing.is_empty() {
        let labels = FILE_LABELS.replacen("export function", "function", 1);
        let panel = PANEL.replacen("export function", "function", 1);
        let structure = STRUCTURE.replacen("export function", "function", 1);
        let reply_tracker = REPLIES.replacen("export function", "function", 1);
        let gallery = GALLERY.replacen("export function", "function", 1);
        let typography = theme_core::TYPOGRAPHY.replacen("export function", "function", 1);
        let entries = channel.catalog(&missing, owner, catalog.entries())?;
        let install = format!(
            "(()=>{{const sheet=window[Symbol.for('local.codex.theme.studio.sheet')];
            if(sheet?.owner!=={})return null;
            if(!sheet.panel)({panel})(sheet,{entries},{gallery},{typography},{labels},{structure},{reply_tracker},{});
            delete sheet.catalogParts;
            return sheet.panel.refresh({},{settings});}})()",
            json!(owner),
            catalog.revision,
            json!(selected)
        );
        replies.extend(channel.send(&missing, install)?);
    }
    let mut active = false;
    let mut opened = false;
    let mut latest = None;
    let mut fonts = vec![];
    let mut requests = vec![];
    for (page, result) in ids.iter().chain(&missing).zip(replies) {
        let Ok(result) = result else { continue };
        if result["request"].is_object() {
            requests.push((page, result["request"].clone()))
        }
        active |= result["active"] == true;
        if controls.safe {
            continue;
        }
        if let Some(font) = result["font"].as_str().filter(|s| s.len() < 20) {
            fonts.push((page, font.to_owned()));
        }
        opened |= result["open"] == true;
        if let Some(value) = result.get("selection")
            && let Ok(choice) = serde_json::from_value::<Selection>(value.clone())
            && choice.valid(catalog)
        {
            let time = result["time"].as_u64().unwrap_or_default();
            if latest.as_ref().is_none_or(|(last, _)| time > *last) {
                latest = Some((time, choice));
            }
        }
    }
    let changed = latest.is_some() || !requests.is_empty();
    let mut choice = latest
        .map(|(_, choice)| choice)
        .unwrap_or_else(|| selected.clone());
    for (page, op) in requests {
        if op.get("maintenance").is_some() {
            controls.request(dir, &op);
            continue;
        }
        if controls.safe {
            continue;
        }
        let response = catalog
            .request(page, &op)
            .unwrap_or_else(|e| json!({"error":e}));
        if let Some(id) = response["installed"].as_str() {
            choice.choice = id.to_owned();
            choice.last = id.to_owned();
        } else if let Some(id) = response["removed"].as_str() {
            choice.fonts.remove(id);
            if choice.last == id {
                choice.choice = "native".into();
                choice.last = "4".into()
            }
        } else {
            // 页面只拿到可读元数据及一次性确认编号。
            let ack = format!(
                "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];if(s?.owner==={})s.panel?.respond({});}})()",
                json!(owner),
                response
            );
            let _ = channel.send(std::slice::from_ref(page), ack);
        }
    }
    if choice != selected {
        let bytes = serde_json::to_vec(&choice).map_err(|_| "主题选项无效")?;
        storage::atomic_write(&dir.join("choice"), &bytes).map_err(|_| "保存主题选择失败")?;
    }
    for (page, font) in &fonts {
        channel.font(page, owner, font);
    }
    if active {
        Ok(opened || changed || !fonts.is_empty())
    } else {
        Err("等待应用页面就绪".into())
    }
}

/// 仅列举本服务允许操作的窗口，诊断与注入共用筛选规则。
pub(crate) fn pages(instance: &Instance) -> Result<Vec<String>> {
    #[cfg(test)]
    let fixture = fixture_url(instance);
    cdp::targets(
        instance,
        #[cfg(test)]
        fixture.as_deref(),
    )
}

#[cfg(test)]
fn fixture_url(instance: &Instance) -> Option<String> {
    std::env::var("STUDIO_EDGE_PID")
        .ok()
        .filter(|p| p == &instance.pid.to_string())
        .map(|_| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/client.html")
                .canonicalize()
                .unwrap();
            format!("{}?target=main", url::Url::from_file_path(path).unwrap())
        })
}

fn clear(instance: &Instance, owner: &str) {
    if let Ok(ids) = pages(instance) {
        let _ = cdp::send(instance, &ids, cdp::restore(owner), false);
    }
}

fn lock(dir: &Path, name: &str) -> Result<fs::File> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(name))
        .map_err(|_| "无法打开服务锁")?;
    file.try_lock().map_err(|_| "文件正在使用")?;
    Ok(file)
}

// 服务主循环会等待 CDP、面板和主题库。检测独立运行，退出前必须先停止并回收线程。
struct LaunchWatch {
    stop: mpsc::Sender<()>,
    events: mpsc::Receiver<Result<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl LaunchWatch {
    // 在读取主题库和首次连接之前建立基线，接管时再核对当前商店版本及安装标识。
    fn start(dir: &Path, installation: u16) -> Result<Self> {
        let dir = dir.to_owned();
        let mut menu = windows::StartMenu::begin();
        Self::spawn(move || menu.poll(&dir, installation))
    }

    // 无事件时只通知停止，不向主线程堆积轮询结果。
    fn spawn(mut poll: impl FnMut() -> Result<bool> + Send + 'static) -> Result<Self> {
        let (stop, shutdown) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("start-menu".into())
            .spawn(move || {
                let warm = Instant::now() + Duration::from_secs(30);
                loop {
                    let now = Instant::now();
                    let result = poll();
                    if !matches!(result, Ok(false)) && tx.send(result.map(|_| ())).is_err() {
                        break;
                    }
                    // 登录初期缩短采样间隔，稳定后降低开销。扣除枚举耗时，慢轮次仍给停机信号留机会。
                    let period = Duration::from_millis(if now < warm { 15 } else { 30 });
                    let wait = period
                        .saturating_sub(now.elapsed())
                        .max(Duration::from_millis(1));
                    if !matches!(
                        shutdown.recv_timeout(wait),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            })
            .map_err(|_| "无法启动原版图标检测线程。")?;
        Ok(Self {
            stop,
            events,
            worker: Some(worker),
        })
    }
}

impl Drop for LaunchWatch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// 登录后先启动原版入口监听，已有窗口和日常连接由主循环单独处理。
pub fn run(folder: &Path) -> Result<()> {
    let dir = folder.join("resident");
    let enabled = dir.join("enabled");
    let Some(installation) = fs::read_to_string(&enabled)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|v| *v > 0)
    else {
        return Ok(());
    };
    let Ok(_single) = lock(&dir, "service.lock") else {
        return Ok(());
    };
    #[cfg(test)]
    let fixture = std::env::var("STUDIO_EDGE_PID")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(|pid| Instance::attach(pid, installation))
        .transpose()?;
    #[cfg(not(test))]
    let fixture: Option<Instance> = None;
    let mut health = std::env::var_os("CODEX_THEME_HEALTH").is_some();
    #[cfg(test)]
    if let Some(edge) = fixture.as_ref()
        && std::env::var("THEME_TEST_HUB").as_deref() == Ok("1")
    {
        return managed::run(edge, &dir, installation);
    }
    let mut upgrade = fixture.is_none() && !registration::migrated(&dir, installation);
    let mut watch = if fixture.is_none() && !health && dir.join("start-menu").is_file() {
        LaunchWatch::start(&dir, installation).ok()
    } else {
        None
    };
    // 先建立启动监听再初始化托盘；测试实例和仅服务安装不创建窗口。
    let _tray = (fixture.is_none() && !cfg!(test))
        .then(|| folder.parent().and_then(crate::tray::Tray::start));
    let owner = Uuid::new_v4().to_string();
    storage::atomic_write(&dir.join("owner"), owner.as_bytes())
        .map_err(|_| "无法写入本轮服务标记。")?;
    let mut target: Option<Instance> = None;
    let mut fast_until = Instant::now();
    let mut last = String::new();
    let mut controls = Controls::new(&dir);
    let mut catalog = if controls.safe {
        Catalog::default()
    } else {
        Catalog::load(&dir)
    };
    let ready = format!("{owner} {}", release::CURRENT);
    let mut next = Instant::now();
    while enabled.is_file() {
        controls.tick(&dir);
        let safe = dir.join("safe-mode").is_file();
        if controls.safe != safe {
            // 变更代次使所有窗口丢弃旧面板、待确认的导入及尚未提交的选择。
            let revision = catalog.revision + 1;
            catalog = if safe {
                Catalog::default()
            } else {
                Catalog::load(&dir)
            };
            catalog.revision = revision;
            controls.safe = safe;
            next = Instant::now();
        }
        // 退出后尽快建立新基线，避免等待上一轮样式同步的三秒间隔。
        if target.as_ref().is_some_and(|client| !client.running()) {
            next = Instant::now();
        }
        if next <= Instant::now() {
            let mut delay = 3;
            let mut healthy = false;
            let status = (|| -> Result<&str> {
                if !target.as_ref().is_some_and(Instance::running) {
                    target = None;
                    // 刚重开时端口可能还没绑定，短暂加快连接检查，避免首屏等满五秒。
                    delay = if Instant::now() < fast_until { 0 } else { 5 };
                    target = if let Some(edge) = fixture.as_ref() {
                        if !edge.running() {
                            return Ok("等待测试窗口");
                        }
                        Some(Instance::attach(edge.pid, installation)?)
                    } else {
                        let current = windows::locate()?;
                        controls.host.clone_from(&current.version);
                        release::compatible(&current.version)?;
                        let app = windows::existing(&current.exe, Target::Main)?;
                        if app.as_ref().is_some_and(|v| !v.belongs_to(installation)) {
                            return Err(
                                "客户端属于其他主题服务安装，请完全退出后从原版图标重新打开。"
                                    .into(),
                            );
                        }
                        app
                    };
                }
                let Some(client) = target.as_ref() else {
                    healthy = true;
                    return Ok("等待 ChatGPT 启动");
                };
                delay = if Instant::now() < fast_until { 0 } else { 3 };
                let ids = pages(client)?;
                if ids.is_empty() {
                    return Ok("等待 ChatGPT 窗口");
                }
                // 面板打开时及时保存选择，关闭后恢复低频保活。
                delay = if apply(client, &ids, &owner, &dir, &mut catalog, &mut controls)? {
                    0
                } else {
                    3
                };
                if health {
                    crate::diagnostics::probe(client, &dir, installation)?;
                    healthy = true;
                }
                Ok("已连接 · 在 ChatGPT 设置的外观页切换主题")
            })();
            // 宿主仍在运行时监听也可能变化。失败后重新按进程发现，避免一直尝试旧端口。
            if status.is_err() && target.as_ref().is_some_and(Instance::is_dynamic) {
                target = None;
            }
            // 旧版无身份窗口和普通窗口均留待用户重开。安装器尚在父进程链上时也只验服务。
            if health
                && (healthy
                    || status.as_ref().is_err_and(|e| {
                        matches!(
                            e.as_str(),
                            windows::MAIN_BUSY | windows::PARENT_BUSY | windows::IDENTITY_ERROR
                        )
                    }))
            {
                storage::atomic_write(&dir.join("ready"), ready.as_bytes())
                    .map_err(|_| "无法写入验活记录。")?;
                health = false;
            }
            let message = status.map(str::to_owned).unwrap_or_else(|e| {
                if e == windows::MAIN_BUSY {
                    "等待普通启动的 ChatGPT 完全退出后重开".into()
                } else {
                    e
                }
            });
            if message != last {
                let _ = storage::atomic_write(&dir.join("status"), message.as_bytes());
                last = message;
            }
            next = Instant::now() + Duration::from_secs(delay);
        }
        // 旧更新器在验活后才释放安装锁。新安装已有迁移标记，不访问任何快捷方式。
        if upgrade && !health {
            match registration::complete_upgrade(folder, installation) {
                Ok(done) => upgrade = !done,
                Err(reason) => {
                    upgrade = false;
                    let _ = storage::atomic_write(&dir.join("status"), reason.as_bytes());
                }
            }
        }
        // 连接加速和启动检测互不阻塞。监听线程断开后重新启动，不受客户端版本切换影响。
        if fixture.is_none() && !health && dir.join("start-menu").is_file() {
            if watch.is_none() {
                match LaunchWatch::start(&dir, installation) {
                    Ok(active) => watch = Some(active),
                    Err(e) => {
                        let _ = storage::atomic_write(&dir.join("status"), e.as_bytes());
                        thread::sleep(Duration::from_millis(350));
                        continue;
                    }
                }
            }
        } else {
            watch = None;
        }
        let wait = if Instant::now() < fast_until {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(350)
        };
        if let Some(active) = &watch {
            match active.events.recv_timeout(wait) {
                Ok(Ok(())) => {
                    fast_until = Instant::now() + Duration::from_secs(10);
                    next = Instant::now();
                }
                Ok(Err(message)) => {
                    let _ = storage::atomic_write(&dir.join("status"), message.as_bytes());
                    last = message;
                    next = Instant::now() + Duration::from_secs(10);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => watch = None,
            }
        } else {
            thread::sleep(wait);
        }
    }
    drop(watch);
    if let Some(client) = target.as_ref() {
        clear(client, &owner)
    }
    let _ = fs::remove_file(dir.join("status"));
    let _ = fs::remove_file(dir.join("owner"));
    let _ = fs::remove_file(dir.join("ready"));
    Ok(())
}

#[test]
fn presets_are_self_contained() {
    let items: Vec<Value> = serde_json::from_str(BUILTINS).unwrap();
    assert!(items.len() >= 24);
    assert_eq!(
        items
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect::<HashSet<_>>()
            .len(),
        items.len()
    );
    assert!(items.iter().all(|item| valid(item["id"].as_str().unwrap())));
    assert_eq!(items[0]["css"], "");
    assert!(
        items[1..24]
            .iter()
            .all(|item| item["css"].as_str().unwrap().contains("--studio-chat:"))
    );
    let dir = tempfile::tempdir().unwrap();
    for (id, expected) in [
        ("studio", "native"),
        ("unknown", "native"),
        ("4", "4"),
        ("catppuccin-latte", "catppuccin-latte"),
    ] {
        fs::write(dir.path().join("choice"), id).unwrap();
        assert_eq!(selection(dir.path(), &Catalog::default()).choice, expected);
    }
}

#[test]
fn conversation_width_persists_across_themes_and_accepts_old_settings() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("choice");
    let catalog = Catalog::default();
    fs::write(&file, r#"{"choice":"4","last":"4","fonts":{}}"#).unwrap();
    let mut saved = selection(dir.path(), &catalog);
    assert_eq!(saved.choice, "4");
    assert_eq!(saved.conversation_width, ConversationWidth::default());
    for (id, mode) in [
        ("4", "narrow"),
        ("native", "narrow"),
        ("2", "full"),
        ("1", "wide"),
        ("4", "default"),
    ] {
        saved.choice = id.into();
        if id != "native" {
            saved.last = id.into();
        }
        saved.conversation_width = serde_json::from_value(json!({"mode": mode})).unwrap();
        let value = json!(saved);
        assert_eq!(value["conversationWidth"], json!({"mode":mode}));
        fs::write(&file, value.to_string()).unwrap();
        assert_eq!(selection(dir.path(), &catalog), saved);
    }
    for (mode, pixels, expected) in [
        ("custom", 0, WidthMode::Default),
        ("custom", 479, WidthMode::Default),
        ("custom", 480, WidthMode::Narrow),
        ("custom", 640, WidthMode::Narrow),
        ("custom", 688, WidthMode::Default),
        ("custom", 736, WidthMode::Default),
        ("custom", 848, WidthMode::Default),
        ("custom", 960, WidthMode::Wide),
        ("custom", 3840, WidthMode::Wide),
        ("custom", 3841, WidthMode::Default),
        ("custom", u16::MAX, WidthMode::Default),
        ("wide", 512, WidthMode::Wide),
        ("default", 512, WidthMode::Default),
        ("full", 1279, WidthMode::Full),
    ] {
        let mut value = json!(saved);
        value["conversationWidth"] = json!({"mode":mode,"pixels":pixels});
        assert!(serde_json::from_value::<Selection>(value.clone()).is_err());
        let recovered = Selection::from_disk(&value.to_string()).unwrap();
        assert_eq!(recovered.conversation_width.mode, expected);
        assert_eq!(recovered.choice, saved.choice);
    }
    for invalid in [
        json!({"mode":"arbitrary","pixels":1080}),
        json!({"mode":"custom","pixels":"100vw"}),
        json!({"mode":"custom","pixels":512.5}),
    ] {
        assert!(serde_json::from_value::<ConversationWidth>(invalid.clone()).is_err());
        let mut value = json!(saved);
        value["conversationWidth"] = invalid;
        let recovered = Selection::from_disk(&value.to_string()).unwrap();
        assert_eq!(recovered.choice, "4");
        assert_eq!(recovered.conversation_width, ConversationWidth::default());
    }
}

#[test]
fn packaged_font_ids_only() {
    for id in ["sarasa", "slab", "inter", "google", "googleCode"] {
        assert!(font_data(id).is_some(), "字体校验失败 {id}");
    }
    assert!(font_data("../choice").is_none());
}

#[test]
fn separate_fonts_survive_native_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = selection(dir.path(), &Catalog::default());
    saved.fonts.insert(
        "4".into(),
        Fonts {
            ui: "sarasa".into(),
            body: "serif".into(),
            code: "mono".into(),
        },
    );
    assert!(saved.valid(&Catalog::default()));
    fs::write(
        dir.path().join("choice"),
        serde_json::to_vec(&saved).unwrap(),
    )
    .unwrap();
    assert_eq!(selection(dir.path(), &Catalog::default()), saved);
    saved.fonts.get_mut("4").unwrap().body = "unknown".into();
    assert!(!saved.valid(&Catalog::default()));
    saved.fonts.clear();
    saved.choice = "0".into();
    assert!(!saved.valid(&Catalog::default()));
}

#[test]
fn launch_watch_keeps_sampling_during_slow_service_work() {
    let (tx, rx) = mpsc::channel();
    let mut samples = 0;
    let watch = LaunchWatch::spawn(move || {
        samples += 1;
        tx.send(samples).unwrap();
        match samples {
            2 => Ok(true),
            3 => Err("重开失败".into()),
            _ => Ok(false),
        }
    })
    .unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
    // 主线程超过整个发现时限未读通知。两条结果应按顺序保留，后续采样仍继续。
    thread::sleep(Duration::from_millis(600));
    assert_eq!(watch.events.try_recv().unwrap(), Ok(()));
    assert_eq!(watch.events.try_recv().unwrap(), Err("重开失败".into()));
    assert!(watch.events.try_recv().is_err());
    drop(watch);
    assert!(rx.into_iter().last().unwrap() >= 4);
}

/// 在本轮隔离的官方窗口应用或续期正式主题，检查面板、样式表和计算样式。
#[cfg(test)]
pub(crate) fn check_store_theme(
    client: &Instance,
    root: &Path,
    owner: &str,
    installation: u16,
) -> Result<()> {
    let dir = root.join("resident");
    if !dir.exists() {
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("owner"), owner).unwrap();
        let mut selected = selection(&dir, &Catalog::default());
        selected.choice = "4".into();
        selected.last = "4".into();
        fs::write(dir.join("choice"), json!(selected).to_string()).unwrap();
    }
    let ids = pages(client)?;
    apply(
        client,
        &ids,
        owner,
        &dir,
        &mut Catalog::default(),
        &mut Controls::default(),
    )?;
    let (windows, mode) = crate::diagnostics::probe(client, &dir, installation)?;
    if windows == 0 || mode != "theme" {
        return Err("独立窗口主题未生效".into());
    }
    Ok(())
}

/// 在测试指定的独立窗口验证面板定位和撤销。
#[cfg(test)]
pub fn check_panel(client: &Instance, ids: &[String]) -> Result<()> {
    let root = tempfile::tempdir().map_err(|_| "无法创建临时测试目录")?;
    let dir = root.path().join("resident");
    fs::create_dir(&dir).unwrap();
    let owner = Uuid::new_v4().to_string();
    let probe = || -> Result<Value> {
        let mut items = cdp::send(client, ids, include_str!("settings-test.js").into(), true)?;
        items.remove(0)
    };
    let original = probe()?;
    let result = (|| -> Result<()> {
        for (key, name, mode, label) in [
            ("4", "草墨石砚", WidthMode::Default, Some("默认")),
            ("4", "草墨石砚", WidthMode::Narrow, Some("窄")),
            ("4", "草墨石砚", WidthMode::Wide, Some("宽")),
            ("4", "草墨石砚", WidthMode::Full, Some("填充")),
            ("native", "原版", WidthMode::Full, None),
        ] {
            let mut selected = selection(&dir, &Catalog::default());
            selected.choice = key.into();
            selected.last = "4".into();
            selected.conversation_width.mode = mode;
            fs::write(dir.join("choice"), json!(selected).to_string()).unwrap();
            apply(
                client,
                ids,
                &owner,
                &dir,
                &mut Catalog::default(),
                &mut Controls::default(),
            )?;
            let info = probe()?;
            eprintln!("设置面板 {info}");
            if info["total"].as_u64().unwrap_or_default() < 23
                || info["count"] != 5
                || info["groups"] != 2
                || info["fonts"] != if key == "native" { 0 } else { 3 }
                || info["widthOptions"] != if key == "native" { 0 } else { 4 }
                || info["widthMode"] != json!(label)
                || info["widthInputs"] != 0
                || info["locked"] != (key != "native")
                || info["titleBorder"] != "0px"
                || info["panelDivider"] != "none"
                || info["rowDivider"] != original["rowDivider"]
                || info["pickerHeight"] != if key == "native" { 0 } else { 28 }
                || info["above"] != true
                || info["fit"] != true
                || info["name"] != name
                || info["original"] != true
            {
                return Err("面板定位或布局异常".into());
            }
        }
        Ok(())
    })();
    clear(client, &owner);
    let final_state = probe()?;
    assert_eq!(final_state["count"], 0);
    assert_eq!(final_state["original"], true);
    assert_eq!(final_state["locked"], false);
    assert_eq!(final_state["titleBorder"], original["titleBorder"]);
    root.close().unwrap();
    result
}
