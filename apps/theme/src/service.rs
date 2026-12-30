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

mod bridge;
mod handoff;
pub(crate) mod managed;
mod preferences;

const PANEL: &str = include_str!("panel.mjs");
const SETTINGS_NAV: &str = include_str!("settings-nav.mjs");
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

// 仅首次挂载或目录变化时下发完整面板和主题。续期不读取配置。
fn panel_source(
    entries: &str,
    owner: &str,
    revision: u64,
    selected: &Value,
    settings: &Value,
) -> String {
    let labels = FILE_LABELS.replacen("export function", "function", 1);
    let nav = SETTINGS_NAV.replacen("export function", "function", 1);
    let panel = PANEL.replacen("export function", "function", 1);
    let structure = STRUCTURE.replacen("export function", "function", 1);
    let replies = REPLIES.replacen("export function", "function", 1);
    let gallery = GALLERY.replacen("export function", "function", 1);
    let typography = theme_core::TYPOGRAPHY.replacen("export function", "function", 1);
    format!(
        "(()=>{{const sheet=window[Symbol.for('local.codex.theme.studio.sheet')];
        if(sheet?.owner!=={}||sheet.panel||!sheet.channel)return false;
        ({panel})(sheet,{entries},{gallery},{typography},{labels},{structure},{replies},{revision},{nav});
        delete sheet.catalogParts;
        sheet.panel.refresh({},{settings});
        return true;}})()",
        json!(owner),
        json!(selected)
    )
}

/// 独立诊断枚举当前受管窗口。常驻连接使用目标事件。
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

#[cfg(not(test))]
fn fixture_url(_: &Instance) -> Option<String> {
    None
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
    notice: crate::wake::Notice,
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
        let notice = crate::wake::Notice::new()?;
        let wake = notice.clone();
        let worker = thread::Builder::new()
            .name("start-menu".into())
            .spawn(move || {
                let warm = Instant::now() + Duration::from_secs(30);
                loop {
                    let now = Instant::now();
                    let result = poll();
                    if !matches!(result, Ok(false))
                        && (tx.send(result.map(|_| ())).is_err() || !wake.notify())
                    {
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
            .map_err(|_| "无法监听 ChatGPT 启动。")?;
        Ok(Self {
            notice,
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
    managed::run(fixture.as_ref(), folder, &dir, installation)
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
    let font_data =
        |id: &str| theme_core::font_data(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), id);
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

// 其余实机设置测试复用与正式实例相同的持久会话。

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
    let mut session = managed::Harness::new(
        Instance::attach(client.pid, client.port)?,
        &dir,
        &owner,
        client.port,
    )?;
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
            session.apply(selected)?;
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
    session.close()?;
    let final_state = probe()?;
    assert_eq!(final_state["count"], 0);
    assert_eq!(final_state["original"], true);
    assert_eq!(final_state["locked"], false);
    assert_eq!(final_state["titleBorder"], original["titleBorder"]);
    root.close().unwrap();
    result
}
