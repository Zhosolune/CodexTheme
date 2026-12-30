//! 常驻服务的持久会话、隔离文档与事件同步。
use super::bridge::{Operation, Packet, State};
use super::*;
use crate::cdp::hub::{Event, Hub, Page};
use crate::wake::{self, Directory};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{HashMap, VecDeque};
use std::os::windows::io::{AsHandle, BorrowedHandle};

mod plans;

const WORLD: &str = "CodexTheme";
const BLOCK: usize = 256 * 1024;
const INVALID: &str = "受管页面上下文已变更。";

struct Context {
    id: u64,
    frame: String,
    unique: String,
}

struct Document {
    plans: Option<plans::Pair>,
    scope: String,
    last: u64,
    mounted: bool,
    page: Page,
    world: Option<Context>,
    defaults: HashMap<String, Context>,
    contexts: HashMap<u64, Context>,
}

struct Job {
    page: Page,
    font: String,
    token: Uuid,
    data: Option<Vec<u8>>,
    offset: usize,
}

// 同一时间只允许一份字体读取与校验，取消任务后也先等旧工作结束。
struct Loading {
    token: Uuid,
    worker: thread::JoinHandle<Option<Vec<u8>>>,
}

struct Session {
    resident: std::path::PathBuf,
    history: Option<crate::history::History>,
    loading: Option<Loading>,
    registrations: HashMap<String, (String, String)>,
    retry: Option<Instant>,
    queue: VecDeque<(Page, Packet)>,
    overflow: bool,
    hub: Hub,
    docs: HashMap<String, Document>,
    fonts: VecDeque<Job>,
    changed: bool,
}

impl Session {
    fn open(client: Instance, installation: u16, dir: &Path) -> Result<Self> {
        #[cfg(test)]
        let fixture = fixture_url(&client);
        let hub = Hub::connect(
            || Ok(client),
            installation,
            #[cfg(test)]
            fixture,
        )?;
        Ok(Self {
            resident: dir.to_owned(),
            history: None,
            loading: None,
            registrations: HashMap::new(),
            retry: None,
            queue: VecDeque::new(),
            overflow: false,
            hub,
            docs: HashMap::new(),
            fonts: VecDeque::new(),
            changed: false,
        })
    }

    fn forget(&mut self, page: &Page) {
        self.queue.retain(|(source, _)| source != page);
        self.docs.remove(&page.target);
        self.fonts.retain(|job| job.page != *page);
        self.changed = true;
    }

    // 各次调用均驱动事件循环，导航和销毁立即取消本页任务。
    fn process(&mut self, event: Event) {
        match event {
            Event::Removed(page) => {
                self.registrations.remove(&page.target);
                self.forget(&page)
            }
            Event::Navigated(previous, page) => {
                self.forget(&previous);
                self.process(Event::Attached(page));
            }
            Event::Attached(page) => {
                if let Some(old) = self.docs.get(&page.target) {
                    self.forget(&old.page.clone());
                }
                self.docs.insert(
                    page.target.clone(),
                    Document {
                        plans: None,
                        scope: String::new(),
                        last: 0,
                        mounted: false,
                        page,
                        world: None,
                        defaults: HashMap::new(),
                        contexts: HashMap::new(),
                    },
                );
                self.changed = true;
            }
            Event::Notice(page, method, params) => {
                let Some(doc) = self
                    .docs
                    .get_mut(&page.target)
                    .filter(|doc| doc.page == page)
                else {
                    return;
                };
                if method == "Runtime.bindingCalled" {
                    if params["name"] != "__codexThemeBridge"
                        || !doc
                            .world
                            .as_ref()
                            .is_some_and(|ctx| ctx.id == params["executionContextId"])
                    {
                        return;
                    }
                    let Some(raw) = params["payload"].as_str().filter(|s| s.len() <= 704 * 1024)
                    else {
                        return;
                    };
                    // 历史消息只在同一隔离上下文内接受，独立解析，永不分派为面板操作。
                    if let Some(body) = raw.strip_prefix("plans:") {
                        if let Some(pair) = &doc.plans
                            && let Some((key, data)) = body.split_once(':')
                            && key == pair.epoch.to_string()
                            && data.len() <= 36 * 1024
                        {
                            if self.history.is_none() {
                                self.history = crate::history::History::start(&self.resident);
                            }
                            if let Some(history) = &self.history {
                                history.submit(page, pair.epoch, data);
                            }
                        }
                        return;
                    }
                    let Ok(packet) = serde_json::from_str::<Packet>(raw) else {
                        return;
                    };
                    if packet.scope != doc.scope || packet.id == 0 || packet.scope.is_empty() {
                        return;
                    }
                    if self.queue.len() >= 64 || (raw.len() > 65536 && self.queue.len() >= 3) {
                        self.overflow = true;
                        return;
                    }
                    self.queue.push_back((page, packet));
                } else if method == "Runtime.executionContextCreated" {
                    let ctx = &params["context"];
                    if let (Some(id), Some(frame), Some(unique)) = (
                        ctx["id"].as_u64(),
                        ctx["auxData"]["frameId"].as_str(),
                        ctx["uniqueId"].as_str(),
                    ) && !unique.is_empty()
                    {
                        let context = Context {
                            id,
                            frame: frame.into(),
                            unique: unique.into(),
                        };
                        if ctx["auxData"]["isDefault"] == true {
                            doc.defaults.insert(frame.into(), context);
                        } else if ctx["name"] == WORLD && ctx["auxData"]["isDefault"] == false {
                            doc.contexts.insert(id, context);
                        }
                    }
                } else if method == "Runtime.executionContextDestroyed"
                    && let Some(id) = params["executionContextId"].as_u64()
                {
                    doc.contexts.remove(&id);
                    doc.defaults.retain(|_, ctx| ctx.id != id);
                    if doc.world.as_ref().is_some_and(|ctx| ctx.id == id) {
                        doc.world = None;
                        doc.mounted = false;
                        doc.scope.clear();
                        self.fonts.retain(|job| job.page != page);
                        self.changed = true;
                    }
                }
            }
            Event::Answer(page, id, result) => self.plan_answer(&page, id, result),
        }
    }

    fn call(&mut self, page: &Page, method: &str, params: Value, priority: bool) -> Result<Value> {
        let id = self.hub.request(page, method, params, priority)?;
        let end = Instant::now() + Duration::from_secs(5);
        let registration = matches!(
            method,
            "Page.addScriptToEvaluateOnNewDocument" | "Page.removeScriptToEvaluateOnNewDocument"
        );
        while self.hub.current(page) || (registration && self.hub.same_session(page)) {
            let Some(event) = self
                .hub
                .next(end.saturating_duration_since(Instant::now()))?
            else {
                break;
            };
            match event {
                Event::Answer(target, reply, result) if target == *page && reply == id => {
                    return result;
                }
                other => self.process(other),
            }
        }
        Err(INVALID.into())
    }

    fn world(&mut self, page: &Page) -> Result<String> {
        let doc = self
            .docs
            .get(&page.target)
            .filter(|d| d.page == *page)
            .ok_or(INVALID)?;
        if let Some(ctx) = doc.world.as_ref() {
            return Ok(ctx.unique.clone());
        }
        self.call(page, "Page.enable", json!({}), true)?;
        self.call(page, "Runtime.enable", json!({}), true)?;
        self.call(
            page,
            "Runtime.addBinding",
            json!({"name":"__codexThemeBridge","executionContextName":WORLD}),
            true,
        )?;
        let tree = self.call(page, "Page.getFrameTree", json!({}), true)?;
        let frame = &tree["frameTree"]["frame"];
        if frame.get("parentId").is_some()
            || !self
                .hub
                .allowed(&page.target, &json!("page"), &frame["url"])
        {
            return Err(INVALID.into());
        }
        let frame_id = frame["id"].as_str().ok_or(INVALID)?;
        let created = self.call(
            page,
            "Page.createIsolatedWorld",
            json!({"frameId":frame_id,"worldName":WORLD}),
            true,
        )?;
        let id = created["executionContextId"].as_u64().ok_or(INVALID)?;
        let doc = self.docs.get_mut(&page.target).ok_or(INVALID)?;
        let world = doc
            .contexts
            .remove(&id)
            .filter(|ctx| ctx.frame == frame_id)
            .ok_or(INVALID)?;
        let unique = world.unique.clone();
        doc.world = Some(world);
        Ok(unique)
    }

    // 默认世界只安装静态的目录显示逻辑，精确匹配主框架及上下文，调用结果只有布尔值。
    fn directory(&mut self, page: &Page, owner: &str) -> Result<()> {
        let doc = self.docs.get(&page.target).ok_or(INVALID)?;
        let world = doc.world.as_ref().ok_or(INVALID)?;
        let unique = doc
            .defaults
            .get(&world.frame)
            .ok_or(INVALID)?
            .unique
            .clone();
        let name = json!(format!("codex-theme-file-{}", Uuid::new_v4()));
        let scope = Uuid::new_v4().to_string();
        let parts = FILE_LABELS
            .split_once("// @directory-start")
            .and_then(|(_, s)| s.split_once("// @directory-end"))
            .ok_or(INVALID)?
            .0;
        let install = include_str!("directory.mjs").replace("// @directory-helpers", parts);
        let prepare=format!("(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];
            if(s?.owner!=={}||s.panel)return false;
            s.stopDirectory?.();s.directoryEvent={name};s.channel='{scope}';
            s.stopDirectory=()=>{{document.dispatchEvent(new Event({name}+'-stop'));delete s.directoryEvent;delete s.stopDirectory;}};
            return true;}})()",json!(owner));
        if self.evaluate(page, &prepare, true)? != true {
            return Err(INVALID.into());
        }
        let doc = self.docs.get_mut(&page.target).ok_or(INVALID)?;
        doc.scope = scope;
        doc.last = 0;
        let reply = self.call(
            page,
            "Runtime.evaluate",
            json!({"expression":format!("({install})({name})"),
            "uniqueContextId":unique,"returnByValue":true}),
            true,
        )?;
        if reply["result"]["value"] != true {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn evaluate(&mut self, page: &Page, expression: &str, priority: bool) -> Result<Value> {
        let unique = self.world(page)?;
        let mut reply = self.call(
            page,
            "Runtime.evaluate",
            json!({"expression":expression,"uniqueContextId":unique,
            "returnByValue":true,"awaitPromise":false}),
            priority,
        )?;
        if !self
            .docs
            .get(&page.target)
            .and_then(|doc| doc.world.as_ref())
            .is_some_and(|ctx| ctx.unique == unique)
        {
            return Err(INVALID.into());
        }
        Ok(reply["result"]["value"].take())
    }

    // 每次最多投递一个块，等待确认后再释放额度。循环可在块间调度主题操作和退出。
    fn transfer(&mut self, owner: &str) -> Result<()> {
        let loaded = if let Some(task) = &self.loading {
            if !task.worker.is_finished() {
                return Ok(());
            }
            let task = self.loading.take().unwrap();
            let data = task.worker.join().unwrap_or_default();
            if self.fonts.front().is_none_or(|job| job.token != task.token) {
                return Ok(());
            }
            Some(data)
        } else {
            None
        };
        let Some(mut job) = self.fonts.pop_front() else {
            return Ok(());
        };
        if !self.hub.current(&job.page) {
            return Ok(());
        }
        let (kind, offset, encoded) = if let Some(data) = &job.data {
            if job.offset == data.len() {
                ("finish", job.offset, None)
            } else {
                let end = (job.offset + BLOCK).min(data.len());
                let start = job.offset;
                job.offset = end;
                ("chunk", start, Some(STANDARD.encode(&data[start..end])))
            }
        } else if let Some(data) = loaded {
            let Some(data) = data else { return Ok(()) };
            let len = data.len();
            job.data = Some(data);
            ("begin", len, None)
        } else {
            #[cfg(test)]
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            #[cfg(not(test))]
            let root = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_owned))
                .ok_or("字体目录不可用。")?;
            let font = job.font.clone();
            let worker = thread::Builder::new()
                .name("theme-font".into())
                .spawn(move || theme_core::font_bytes(&root, &font))
                .map_err(|_| "无法创建字体读取线程。")?;
            self.loading = Some(Loading {
                token: job.token,
                worker,
            });
            self.fonts.push_front(job);
            return Ok(());
        };
        let token = job.token.to_string();
        let script = |kind: &str, offset: usize, data: Option<String>| {
            format!(
                "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];return s?.owner==={}&&s.panel?.fontBlock({},{},{},{},{});}})()",
                json!(owner),
                json!(token),
                json!(kind),
                json!(job.font),
                offset,
                json!(data)
            )
        };
        let reply = self.evaluate(&job.page, &script(kind, offset, encoded), false);
        match reply {
            Ok(Value::Bool(true)) if kind != "finish" => self.fonts.push_front(job),
            Ok(Value::Bool(true)) => {}
            _ if self.hub.current(&job.page) => {
                let _ = self.evaluate(&job.page, &script("cancel", 0, None), true);
            }
            _ => {}
        }
        Ok(())
    }
}

impl Session {
    // 内置目录已超过 2 MiB。按 UTF-8 边界拆分纯 JSON，不执行由片段拼接的脚本。
    fn catalog(&mut self, page: &Page, owner: &str, entries: Vec<&Value>) -> Result<String> {
        for (index, source) in [BUILTINS, &json!(entries).to_string()]
            .into_iter()
            .enumerate()
        {
            let mut rest = source;
            let mut part = 0;
            while !rest.is_empty() {
                let (chunk, tail) = rest.split_at(rest.floor_char_boundary(BLOCK.min(rest.len())));
                let init = if index == 0 && part == 0 {
                    "s.catalogParts=[[],[]];"
                } else {
                    ""
                };
                let request = format!(
                    "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];
                    if(s?.owner!=={})return false;{init}
                    const a=s.catalogParts?.[{index}];if(a?.length!=={part})return false;
                    a.push({});return true;}})()",
                    json!(owner),
                    json!(chunk)
                );
                if self.evaluate(page, &request, true)? != true {
                    return Err(INVALID.into());
                }
                part += 1;
                rest = tail;
            }
        }
        self.directory(page, owner)?;
        Ok("sheet.catalogParts.flatMap(a=>JSON.parse(a.join('')))".into())
    }

    fn font(&mut self, id: &str, font: &str) {
        if let Some(doc) = self.docs.get(id)
            && matches!(font, "google" | "inter" | "slab" | "sarasa" | "googleCode")
            && !self
                .fonts
                .iter()
                .any(|job| job.page == doc.page && job.font == font)
        {
            self.fonts.push_back(Job {
                page: doc.page.clone(),
                font: font.into(),
                token: Uuid::new_v4(),
                data: None,
                offset: 0,
            });
        }
    }
}

struct Driver<'a> {
    dir: &'a Path,
    owners: handoff::Owners,
    controls: Controls,
    catalog: Catalog,
    state: State,
    view: Value,
    directory: Option<Directory>,
    refresh_controls: bool,
    renew: Instant,
    healthy: bool,
}

impl Session {
    fn register(&mut self, page: &Page, source: Option<String>) -> Result<()> {
        if let Some((previous, id)) = self.registrations.get(&page.target) {
            if source.as_ref() == Some(previous) {
                return Ok(());
            }
            self.call(
                page,
                "Page.removeScriptToEvaluateOnNewDocument",
                json!({"identifier":id}),
                true,
            )?;
            self.registrations.remove(&page.target);
        }
        if let Some(source) = source {
            let result = self.call(
                page,
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source":source,"worldName":WORLD}),
                true,
            )?;
            let id = result["identifier"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or(INVALID)?;
            self.registrations
                .insert(page.target.clone(), (source, id.into()));
        }
        Ok(())
    }

    fn preflight(&mut self, page: &Page, owners: &handoff::Owners) -> Result<()> {
        if !self.hub.host.verified()? {
            return Err(INVALID.into());
        }
        let isolated = self.world(page)?;
        let doc = &self.docs[&page.target];
        let main = doc
            .defaults
            .get(&doc.world.as_ref().ok_or(INVALID)?.frame)
            .ok_or(INVALID)?
            .unique
            .clone();
        // 分别在旧版默认世界和当前具名世界内比较，脚本不回传实际归属。
        for (unique, legacy) in [(main, true), (isolated, false)] {
            let mut script = String::from(
                "(()=>{const k=Symbol.for('local.codex.theme.studio.sheet'),s=window[k];if(!s)return true;",
            );
            if !legacy {
                script.push_str(&format!(
                    "if(s.owner==={})return true;",
                    json!(owners.current)
                ));
            }
            for old in &owners.previous {
                script.push_str(&format!("if(s.owner==={}){{{};return !window[k]&&!document.adoptedStyleSheets.includes(s);}}",json!(old),cdp::restore(old)));
            }
            script.push_str("return false;})()");
            let r = self.call(
                page,
                "Runtime.evaluate",
                json!({"expression":script,"uniqueContextId":unique,"returnByValue":true}),
                true,
            )?;
            if r["result"]["value"] != true {
                return Err("页面已有其他服务占用。".into());
            }
        }
        Ok(())
    }

    fn push(&mut self, page: &Page, owners: &handoff::Owners, mut msg: Value) -> Result<()> {
        let doc = self.docs.get(&page.target).ok_or(INVALID)?;
        msg["scope"] = json!(doc.scope);
        msg["owner"] = json!(owners.current);
        let script =
            format!("window[Symbol.for('local.codex.theme.studio.sheet')]?.panel?.snapshot({msg})");
        if self.evaluate(page, &script, true)? != true {
            return Err(INVALID.into());
        }
        if let Some(active) = msg["selection"]["taskPlans"].as_bool() {
            self.plan_mode(page, owners, active);
        }
        Ok(())
    }

    fn mounted(&self) -> Vec<Page> {
        self.docs
            .values()
            .filter(|d| d.mounted)
            .map(|d| d.page.clone())
            .collect()
    }

    fn reset(&mut self, page: &Page) {
        self.plan_stop(page);
        if let Some(doc) = self.docs.get_mut(&page.target).filter(|d| d.page == *page) {
            doc.mounted = false;
            doc.scope.clear();
            self.fonts.retain(|j| j.page != *page);
            self.changed = true;
        }
    }
}

impl<'a> Driver<'a> {
    fn new(dir: &'a Path, installation: u16) -> Result<Self> {
        let directory = Directory::open(dir);
        let owners = handoff::Owners::begin(dir, installation)?;
        let controls = Controls::new(dir);
        let catalog = if controls.safe {
            Catalog::default()
        } else {
            Catalog::load(dir)
        };
        let state = State::read(dir, &catalog, controls.safe);
        Ok(Self {
            dir,
            owners,
            controls,
            catalog,
            state,
            view: Value::Null,
            directory,
            refresh_controls: true,
            renew: Instant::now() + Duration::from_secs(6),
            healthy: false,
        })
    }

    fn refresh_all(&self, session: &mut Session) {
        for page in session.mounted() {
            session.reset(&page)
        }
    }

    // 只传播占用状态。确认凭据和主题包始终留在原窗口与服务之间。
    fn import_state(&self, session: &mut Session, expired: Option<&str>) {
        for page in session.mounted() {
            let Some(doc) = session.docs.get(&page.target).filter(|d| d.page == page) else {
                continue;
            };
            let busy = self
                .catalog
                .importing()
                .is_some_and(|scope| scope != doc.scope);
            let ended = expired == Some(doc.scope.as_str());
            self.deliver(
                session,
                &page,
                json!({"importBusy":busy,"importExpired":ended}),
            );
        }
    }

    fn deliver(&self, session: &mut Session, page: &Page, message: Value) {
        if session.push(page, &self.owners, message).is_err() {
            session.reset(page)
        }
    }

    fn controls(&mut self, session: &mut Session) {
        self.controls.tick(self.dir);
        let safe = self.dir.join("safe-mode").is_file();
        if safe != self.controls.safe {
            let revision = self.catalog.revision + 1;
            self.catalog = if safe {
                Catalog::default()
            } else {
                Catalog::load(self.dir)
            };
            self.catalog.revision = revision;
            self.controls.safe = safe;
            let version = self.state.version + 1;
            self.state = State::read(self.dir, &self.catalog, safe);
            self.state.version = version;
            self.refresh_all(session);
        }
        let now = self.controls.view(self.dir);
        if self.view != now {
            self.view = now;
            for page in session.mounted() {
                self.deliver(session, &page, json!({"controls":self.view}));
            }
        }
    }

    fn handle(&mut self, session: &mut Session, page: Page, packet: Packet) {
        let Some(doc) = session.docs.get_mut(&page.target) else {
            return;
        };
        if !doc.mounted
            || doc.page != page
            || doc.scope != packet.scope
            || packet.owner != self.owners.current
        {
            return;
        }
        let mut ack = json!({"ack":packet.id});
        let mut broadcast = false;
        let prior = self.state.selected.choice.clone();
        if packet.id <= doc.last {
            ack = self.state.message();
            ack["ack"] = json!(packet.id);
        } else {
            doc.last = packet.id;
            match packet.op {
                Operation::Maintenance { op } => {
                    self.controls.request(self.dir, &json!(op));
                    self.controls(session);
                    ack["controls"] = self.view.clone();
                }
                _ if self.controls.safe => {
                    ack["error"] = json!("安全模式下不能修改主题。");
                }
                Operation::Font { id } => {
                    session.font(&page.target, &id);
                    return;
                }
                Operation::Library { op } => {
                    let previous = self.catalog.importing().map(str::to_owned);
                    match self.catalog.request(&packet.scope, &json!(op)) {
                        Ok(response)
                            if response["installed"].is_string()
                                || response["removed"].is_string() =>
                        {
                            let mut next = self.state.selected.clone();
                            if let Some(id) = response["installed"].as_str() {
                                next.choice = id.into();
                                next.last = id.into();
                            } else if let Some(id) = response["removed"].as_str() {
                                next.fonts.remove(id);
                                if next.last == id {
                                    next.choice = "native".into();
                                    next.last = "4".into();
                                }
                            }
                            if let Err(e) = self.state.save(self.dir, &self.catalog, next) {
                                self.state.selected = selection(self.dir, &self.catalog);
                                self.controls.report(e);
                            }
                            self.refresh_all(session);
                            return;
                        }
                        Ok(response) => ack["library"] = response,
                        Err(e) => ack["library"] = json!({"error":e}),
                    }
                    self.deliver(session, &page, ack);
                    if previous.as_deref() != self.catalog.importing() {
                        self.import_state(session, None);
                    }
                    return;
                }
                op => {
                    let saved = self.state.change(self.dir, &self.catalog, op);
                    ack = self.state.message();
                    ack["ack"] = json!(packet.id);
                    match saved {
                        Ok(changed) => broadcast = changed,
                        Err(e) => ack["error"] = json!(e),
                    }
                }
            }
        }
        self.deliver(session, &page, ack);
        if broadcast {
            for other in session.mounted() {
                if other != page {
                    self.deliver(session, &other, self.state.message());
                }
            }
            if prior != self.state.selected.choice {
                let source = self.preload(session);
                for p in session.mounted() {
                    if session.register(&p, source.clone()).is_err() {
                        session.reset(&p)
                    }
                }
            }
        }
    }

    fn preload(&self, session: &Session) -> Option<String> {
        if self.controls.safe || self.state.selected.choice == "native" {
            return None;
        }
        static ENTRIES: LazyLock<Vec<Value>> =
            LazyLock::new(|| serde_json::from_str(BUILTINS).expect("内置主题"));
        let item = ENTRIES
            .iter()
            .chain(self.catalog.entries())
            .find(|v| v["id"] == self.state.selected.choice)?;
        let color = |key: &str| {
            item["colors"][key].as_str().filter(|s| {
                s.len() == 7
                    && s.starts_with('#')
                    && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
            })
        };
        let (bg, fg) = (color("chat"), color("text"));
        if bg.is_none() && fg.is_none() {
            return None;
        }
        let fixture = fixture_url(&session.hub.host);
        Some(format!(
            "({})({},{},{},{})",
            include_str!("../preload.mjs"),
            json!(self.owners.current),
            json!(fixture),
            json!(bg),
            json!(fg)
        ))
    }

    fn mount(&mut self, session: &mut Session, page: &Page) -> Result<()> {
        session.preflight(page, &self.owners)?;
        session.register(page, self.preload(session))?;
        let owner = &self.owners.current;
        // 注册上下文更换后重建本页控制器，避免沿用失效的请求编号和待确认操作。
        let reset = format!(
            "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];if(s?.owner==={}){{s.disabled=false;s.settingsRoot=s.panel?.activeRoot?.();s.panel?.dispose();delete s.panel;}}}})()",
            json!(owner)
        );
        session.evaluate(page, &reset, true)?;
        if session.evaluate(page, &cdp::expression(owner), true)?["active"] != true {
            return Err(INVALID.into());
        }
        let entries = session.catalog(page, owner, self.catalog.entries())?;
        let source = panel_source(
            &entries,
            owner,
            self.catalog.revision,
            &self.state.message()["selection"],
            &self.controls.view(self.dir),
        );
        if session.evaluate(page, &source, true)? != true {
            return Err(INVALID.into());
        }
        let mut initial = self.state.message();
        initial["importBusy"] = json!(self.catalog.importing().is_some());
        session.push(page, &self.owners, initial)?;
        session.docs.get_mut(&page.target).ok_or(INVALID)?.mounted = true;
        Ok(())
    }

    fn tick(&mut self, session: &mut Session, installation: u16) -> Result<()> {
        if session.overflow {
            return Err("页面消息拥塞，重新同步。".into());
        }
        // 到期续期顺带复核开关和每日检查，静默时不单独安排秒级维护任务。
        if self.refresh_controls || self.renew <= Instant::now() {
            self.refresh_controls = false;
            self.controls(session);
        }
        if let Some(scope) = self.catalog.reap(|scope| {
            session
                .docs
                .values()
                .any(|doc| doc.mounted && doc.scope == scope)
        }) {
            self.import_state(session, Some(&scope));
        }
        // 持续交互也必须给续期和分块传输让出执行机会。
        if let Some((page, packet)) = session.queue.pop_front() {
            self.handle(session, page, packet);
        }
        if self.renew <= Instant::now() {
            let script = format!(
                "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];return s?.owner==={}&&!!s.panel?.snapshot&&s.renew?.()===true}})()",
                json!(self.owners.current)
            );
            let pages = session.mounted();
            let (pages, timed_out_at) = session.plan_batches(pages, &script)?;
            for page in pages {
                #[cfg(test)]
                if session.plan_renew(&page, &script) {
                    continue;
                }
                if session.evaluate(&page, &script, true) != Ok(Value::Bool(true)) {
                    session.reset(&page)
                } else if self.state.plans && plans::production() {
                    // 一侧租约失效时，等下一次原有主题续期成功后再恢复清单。
                    session.plan_mode(&page, &self.owners, true);
                }
            }
            let renewed = Instant::now();
            // 同步批次若等满应答期限，健康窗口早已续期，避免在其周期上再叠加超时。
            let renewed = timed_out_at.unwrap_or(renewed);
            self.renew = renewed + Duration::from_secs(6);
        }
        if session.changed {
            session.changed = false;
            let pages: Vec<_> = session
                .docs
                .values()
                .filter(|d| !d.mounted)
                .map(|d| d.page.clone())
                .collect();
            for page in pages {
                if self.mount(session, &page).is_err() && session.hub.current(&page) {
                    session.retry = Some(Instant::now() + Duration::from_millis(400));
                }
            }
            if !self.healthy
                && !session.docs.is_empty()
                && session.docs.values().all(|d| d.mounted)
                && crate::diagnostics::probe(&session.hub.host, self.dir, installation)
                    .is_ok_and(|(n, _)| n == session.docs.len())
            {
                self.owners.confirmed(self.dir)?;
                storage::atomic_write(
                    &self.dir.join("ready"),
                    format!("{} {}", self.owners.current, release::CURRENT).as_bytes(),
                )
                .map_err(|_| "无法写入验活记录。")?;
                self.healthy = true;
            } else if !self.healthy && !session.docs.is_empty() && session.retry.is_none() {
                // 首次诊断与导航可能交错，未确认就绪时按限速重试。
                session.retry = Some(Instant::now() + Duration::from_secs(1));
            }
        }
        session.transfer(&self.owners.current)?;
        Ok(())
    }

    // 本机状态变化与 CDP 入站共用一次等待，线程退出由已有句柄通知，无需额外常驻线程。
    fn wait(
        &self,
        watch: Option<&LaunchWatch>,
        font: Option<&Loading>,
        cdp: &[BorrowedHandle<'_>],
        timeout: Duration,
    ) -> Result<()> {
        let mut handles = Vec::with_capacity(7);
        handles.extend(self.directory.as_ref().map(AsHandle::as_handle));
        handles.extend(self.controls.task());
        handles.extend(font.map(|task| task.worker.as_handle()));
        if let Some(watch) = watch {
            handles.push(watch.notice.as_handle());
            handles.extend(watch.worker.as_ref().map(AsHandle::as_handle));
        }
        handles.extend_from_slice(cdp);
        let timeout = if self.directory.is_some() {
            timeout
        } else {
            // 目录不支持通知或重新布防失败时仍需及时停服。
            timeout.min(Duration::from_millis(250))
        };
        wake::wait(&handles, timeout)
    }

    // 先重新布防，再按当前文件状态收敛。队列持续有数据时也不会饿死本机通知。
    fn local_changes(&mut self) -> bool {
        if let Some(dir) = &self.directory {
            if !wake::signaled(dir.as_handle()) {
                return self.controls.task().is_some_and(wake::signaled);
            }
            if !dir.rearm() {
                self.directory = None;
            }
        } else {
            self.directory = Directory::open(self.dir);
        }
        true
    }

    fn cycle(
        &mut self,
        session: &mut Session,
        installation: u16,
        watch: Option<&LaunchWatch>,
        enabled: Option<&Path>,
    ) -> Result<()> {
        let wait = if self.refresh_controls
            || session.changed
            || !session.queue.is_empty()
            || (session.loading.is_none() && !session.fonts.is_empty())
        {
            Duration::ZERO
        } else {
            let mut deadline = self.renew;
            for earlier in [session.retry, self.catalog.expires()]
                .into_iter()
                .flatten()
            {
                deadline = deadline.min(earlier);
            }
            deadline.saturating_duration_since(Instant::now())
        };
        if let Some(event) = session.hub.poll(wait, |cdp, timeout| {
            let mut handles = cdp.to_vec();
            if let Some(history) = &session.history {
                handles.push(history.notice.as_handle())
            }
            self.wait(watch, session.loading.as_ref(), &handles, timeout)
        })? {
            session.process(event)
        }
        session.restore_plans();
        if self.local_changes() {
            // 停服优先于下一次挂载、自动检查和续期。独立挂载夹具不使用安装开关。
            if enabled.is_some_and(|path| !path.is_file()) {
                return Ok(());
            }
            #[cfg(test)]
            if std::env::var_os("THEME_TEST_PLAN_RECONNECT").is_some()
                && fixture_url(&session.hub.host).is_some()
                && std::fs::remove_file(self.dir.join("trial-disconnect")).is_ok()
            {
                return Err("试验主动丢弃本轮 Hub。".into());
            }
            self.refresh_controls = true;
        }
        if session.retry.is_some_and(|at| at <= Instant::now()) {
            session.retry = None;
            session.changed = true
        }
        self.tick(session, installation)
    }
}

impl Session {
    // 清理完成前继续持有安装锁。失败时保留交接记录，其他窗口仍要尝试撤销。
    fn shutdown(mut self, owner: &str, restarting: bool) -> Result<()> {
        let mut error = None;
        let pages: Vec<_> = self.docs.values().map(|d| d.page.clone()).collect();
        for page in pages {
            if !restarting || !self.park_plans(&page, owner) {
                self.plan_stop(&page);
            }
            if let Err(e) = self.register(&page, None) {
                error = Some(e)
            }
            if self
                .docs
                .get(&page.target)
                .is_some_and(|d| d.world.is_some())
            {
                let _ = self.call(
                    &page,
                    "Runtime.removeBinding",
                    json!({"name":"__codexThemeBridge"}),
                    true,
                );
            }
            if !self
                .evaluate(&page, &cdp::restore(owner), true)
                .is_ok_and(|r| r["restored"] == true)
            {
                error = Some("未取得页面清理应答。".into());
            }
        }
        error.map_or(Ok(()), Err)
    }
}

// 每次重连重新核对客户端身份、安装归属与动态端口。测试只接收启动器明确创建的进程。
fn discover(
    edge: Option<&Instance>,
    installation: u16,
    controls: &mut Controls,
) -> Result<Option<Instance>> {
    if let Some(edge) = edge {
        if !edge.running() {
            return Err("测试窗口已退出。".into());
        }
        #[cfg(test)]
        if edge.is_dynamic() {
            // Store 恢复测试只重新发现启动器仍持有的那个进程。
            let host = windows::locate()?;
            return Instance::dynamic(edge.pid, installation, &host.exe).map(Some);
        }
        return Instance::attach(edge.pid, installation).map(Some);
    }
    let current = windows::locate()?;
    controls.host.clone_from(&current.version);
    release::compatible(&current.version)?;
    let client = windows::existing(&current.exe, Target::Main)?;
    if client.as_ref().is_some_and(|v| !v.belongs_to(installation)) {
        return Err("客户端属于其他主题服务安装，请完全退出后从原版图标重新打开。".into());
    }
    Ok(client)
}

pub(super) fn run(
    edge: Option<&Instance>,
    folder: &Path,
    dir: &Path,
    installation: u16,
) -> Result<()> {
    let mut health = std::env::var_os("CODEX_THEME_HEALTH").is_some();
    let mut upgrade = edge.is_none() && !registration::migrated(dir, installation);
    // 登录启动时，主题库与浏览器发现均不得阻塞原版入口监听。
    let mut watch = if edge.is_none() && !health && dir.join("start-menu").is_file() {
        LaunchWatch::start(dir, installation).ok()
    } else {
        None
    };
    let mut driver = Driver::new(dir, installation)?;
    let mut session = None::<Session>;
    let mut next = Instant::now();
    // 由客户端内触发重启时，启动命令退出前不能连接，交接初期尽快复核一次。
    let mut fast_until = if driver.owners.previous.is_empty() {
        next
    } else {
        next + Duration::from_secs(1)
    };
    let mut watch_retry = next;
    let mut failures = 0u32;
    let mut last = String::new();
    let mut uncertain = false;
    let enabled = dir.join("enabled");
    while enabled.is_file() {
        let mut status = None;
        if let Some(current) = session.as_mut() {
            if let Err(reason) = driver.cycle(current, installation, watch.as_ref(), Some(&enabled))
            {
                uncertain = current.hub.host.running();
                session = None;
                driver.healthy = false;
                status = Some(reason);
                next = Instant::now() + Duration::from_millis(200 << failures.min(4));
                failures = failures.saturating_add(1);
            } else if current.docs.is_empty() {
                status = Some("等待 ChatGPT 窗口".to_string());
            } else if current.docs.values().all(|doc| doc.mounted) {
                failures = 0;
                status = Some("已连接 · 在 ChatGPT 设置的 Codex Theme 中管理主题与清单".into());
                if driver.healthy {
                    health = false;
                    uncertain = false
                }
            } else {
                status = Some("等待受管窗口就绪或释放旧主题".into())
            }
        } else if Instant::now() >= next {
            driver.controls.tick(dir);
            next = Instant::now()
                + if Instant::now() < fast_until {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(5)
                };
            let found = discover(edge, installation, &mut driver.controls);
            let ordinary = matches!(&found, Ok(None))
                || found.as_ref().is_err_and(|e| {
                    matches!(
                        e.as_str(),
                        windows::MAIN_BUSY | windows::PARENT_BUSY | windows::IDENTITY_ERROR
                    )
                });
            if health && ordinary && !uncertain {
                storage::atomic_write(
                    &dir.join("ready"),
                    format!("{} {}", driver.owners.current, release::CURRENT).as_bytes(),
                )
                .map_err(|_| "无法写入验活记录。")?;
                health = false;
            }
            match found {
                Ok(Some(client)) => match Session::open(client, installation, dir) {
                    Ok(s) => {
                        session = Some(s);
                        driver.healthy = false;
                        driver.refresh_controls = true;
                        continue;
                    }
                    Err(e) => {
                        status = Some(e);
                        next = Instant::now() + Duration::from_millis(200 << failures.min(4));
                        failures = failures.saturating_add(1);
                    }
                },
                Ok(None) => status = Some("等待 ChatGPT 启动".into()),
                Err(e) if e == windows::MAIN_BUSY => {
                    status = Some("等待普通启动的 ChatGPT 完全退出后重开".into())
                }
                Err(e) => status = Some(e),
            }
        }
        if let Some(message) = status
            && last != message
        {
            let _ = storage::atomic_write(&dir.join("status"), message.as_bytes());
            last = message;
        }
        if upgrade && !health {
            match registration::complete_upgrade(folder, installation) {
                Ok(done) => upgrade = !done,
                Err(reason) => {
                    upgrade = false;
                    let _ = storage::atomic_write(&dir.join("status"), reason.as_bytes());
                }
            }
        }
        if edge.is_none() && !health && dir.join("start-menu").is_file() {
            if watch.is_none() && Instant::now() >= watch_retry {
                match LaunchWatch::start(dir, installation) {
                    Ok(active) => watch = Some(active),
                    Err(reason) => {
                        // status 写入也会触发目录通知，限制失败重试以免自激。
                        watch_retry = Instant::now() + Duration::from_secs(1);
                        let _ = storage::atomic_write(&dir.join("status"), reason.as_bytes());
                    }
                }
            }
        } else {
            watch = None
        }
        if session.is_none() {
            driver.wait(
                watch.as_ref(),
                None,
                &[],
                next.saturating_duration_since(Instant::now()),
            )?;
            if driver.local_changes() && enabled.is_file() {
                driver.controls.tick(dir);
            }
        }
        if let Some(active) = watch.as_ref() {
            // 通知可合并，按顺序处理已到达的全部启动结果。
            loop {
                match active.events.try_recv() {
                    Ok(Ok(())) => {
                        fast_until = Instant::now() + Duration::from_secs(10);
                        next = Instant::now();
                    }
                    Ok(Err(message)) => {
                        let _ = storage::atomic_write(&dir.join("status"), message.as_bytes());
                        last = message;
                        next = Instant::now() + Duration::from_secs(10);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        watch = None;
                        break;
                    }
                }
            }
        }
    }
    drop(watch);
    let restarting = fs::read_to_string(dir.join(registration::RESTART_PLANS))
        .is_ok_and(|owner| owner == driver.owners.current);
    if let Some(active) = session {
        active.shutdown(&driver.owners.current, restarting)?;
    }
    for name in ["ready", "status"] {
        let _ = fs::remove_file(dir.join(name));
    }
    if !restarting && !uncertain && driver.owners.previous.is_empty() {
        for name in ["owner", "handoff.json"] {
            let _ = fs::remove_file(dir.join(name));
        }
    }
    Ok(())
}

/// 在本轮独立商店实例上驱动完整常驻循环，测试不执行任何电源操作。
#[cfg(test)]
pub(crate) fn observe_store(client: Instance, dir: &Path, installation: u16, seconds: u64) {
    let enabled = dir.join("enabled");
    fs::write(&enabled, installation.to_string()).unwrap();
    let exe = windows::locate().unwrap().exe;
    let monitor = Instance::dynamic(client.pid, installation, &exe).unwrap();
    let count = || cdp::sample::HUB.load(std::sync::atomic::Ordering::Relaxed);
    let initial = count();
    thread::scope(|scope| {
        let worker =
            scope.spawn(move || run(Some(&client), dir.parent().unwrap(), dir, installation));
        let result = std::panic::catch_unwind(|| {
            let start = Instant::now();
            let mut previous = std::time::SystemTime::now();
            let mut last_check = Instant::now();
            let mut gap_max = Duration::ZERO;
            let mut success = 0;
            let mut lost = None;
            let mut post_resume = None;
            let mut awaiting_probe = false;
            let mut last_count = initial;
            while start.elapsed() < Duration::from_secs(seconds)
                || previous
                    .elapsed()
                    .is_ok_and(|d| d >= Duration::from_secs(2))
                || lost.is_some()
                || post_resume.is_some_and(|t: Instant| t.elapsed() < Duration::from_secs(14))
            {
                let now = std::time::SystemTime::now();
                let gap = now.duration_since(previous).unwrap_or_default();
                previous = now;
                if gap > Duration::from_secs(2) {
                    post_resume = Some(Instant::now());
                    awaiting_probe = true;
                    eprintln!("检测到调度间隔 {gap:?}");
                    last_check = Instant::now();
                }
                gap_max = gap_max.max(gap);
                let connections = count();
                if connections != last_count {
                    eprintln!(
                        "持久连接序号 {}，观测已过 {:?}",
                        connections - initial,
                        start.elapsed()
                    );
                    last_count = connections;
                    last_check = Instant::now();
                }
                if Instant::now() >= last_check {
                    let ok = connections > initial
                        && dir.join("ready").is_file()
                        && crate::diagnostics::probe(&monitor, dir, installation)
                            .is_ok_and(|(n, mode)| n == 1 && mode == "theme");
                    if ok {
                        if success == 0 {
                            eprintln!("常驻循环及独立探针就绪，观测 {seconds} 秒")
                        }
                        success += 1;
                        if awaiting_probe {
                            eprintln!(
                                "恢复调度后首次独立探针成功 {:?}",
                                post_resume.unwrap().elapsed()
                            );
                            awaiting_probe = false;
                        }
                        if let Some(since) = lost.take() {
                            eprintln!(
                                "独立验活恢复耗时 {:?}",
                                Instant::now().duration_since(since)
                            );
                        }
                        last_check = Instant::now() + Duration::from_secs(2);
                    } else {
                        assert!(
                            lost.get_or_insert_with(Instant::now).elapsed()
                                < Duration::from_secs(15),
                            "独立探针持续未就绪"
                        );
                        last_check = Instant::now() + Duration::from_millis(200);
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
            assert!(success >= 3);
            assert!(
                crate::diagnostics::probe(&monitor, dir, installation)
                    .is_ok_and(|(n, m)| n == 1 && m == "theme")
            );
            eprintln!(
                "持续验活 {success} 次，最大调度间隔 {gap_max:?}，总握手 {}",
                count() - initial
            );
        });
        fs::remove_file(&enabled).unwrap();
        worker.join().unwrap().unwrap();
        if let Err(e) = result {
            std::panic::resume_unwind(e)
        }
        assert!(crate::diagnostics::probe(&monitor, dir, installation).is_err());
    });
}

/// 独立宿主验证持有同一条 Hub 连接，只有验活读取使用短连接。
#[cfg(test)]
pub(crate) struct Harness<'a> {
    session: Session,
    driver: Driver<'a>,
    installation: u16,
}

#[cfg(test)]
impl<'a> Harness<'a> {
    pub fn new(client: Instance, dir: &'a Path, owner: &str, installation: u16) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|_| "测试目录不可用")?;
        fs::write(dir.join("owner"), owner).map_err(|_| "测试归属写入失败")?;
        let session = Session::open(client, installation, dir)?;
        let catalog = Catalog::default();
        let state = State::read(dir, &catalog, false);
        let driver = Driver {
            dir,
            owners: handoff::Owners::test(installation, owner),
            controls: Controls::default(),
            catalog,
            state,
            view: Value::Null,
            directory: Directory::open(dir),
            refresh_controls: true,
            renew: Instant::now(),
            healthy: false,
        };
        Ok(Self {
            session,
            driver,
            installation,
        })
    }

    pub fn host(&self) -> &Instance {
        &self.session.hub.host
    }

    pub(super) fn apply(&mut self, selected: Selection) -> Result<()> {
        self.driver
            .state
            .save(self.driver.dir, &self.driver.catalog, selected)?;
        let limit = Instant::now() + Duration::from_secs(12);
        self.driver.renew = Instant::now();
        while Instant::now() < limit {
            self.driver
                .cycle(&mut self.session, self.installation, None, None)?;
            let pages = self.session.mounted();
            if pages.is_empty() {
                continue;
            }
            for p in pages {
                self.session
                    .push(&p, &self.driver.owners, self.driver.state.message())?;
            }
            if crate::diagnostics::probe(self.host(), self.driver.dir, self.installation).is_ok() {
                return Ok(());
            }
        }
        Err("隔离窗口未通过持久会话验活。".into())
    }

    /// 验证样式和默认世界的隔离边界。
    pub fn verify_theme(&mut self) -> Result<()> {
        let mut selected = self.driver.state.selected.clone();
        selected.choice = "4".into();
        selected.last = "4".into();
        self.apply(selected)?;
        let result = crate::diagnostics::probe(self.host(), self.driver.dir, self.installation)?;
        if result.1 != "theme" {
            return Err("独立窗口主题未生效。".into());
        }
        let ids = pages(self.host())?;
        let check="typeof window[Symbol.for('local.codex.theme.studio.sheet')]==='undefined'&&typeof window.__codexThemeBridge==='undefined'".to_string();
        for result in cdp::send(self.host(), &ids, check, true)? {
            assert_eq!(result?, true);
        }
        Ok(())
    }

    /// 主动撤销后从独立连接复核标记清理。
    pub fn close(self) -> Result<()> {
        let client = Instance::attach(self.host().pid, self.host().port)?;
        let ids = pages(&client)?;
        self.session.shutdown(&self.driver.owners.current, false)?;
        for result in cdp::send(&client,&ids,"getComputedStyle(document.documentElement).getPropertyValue('--codex-theme-ready').trim()".into(),true)?{assert_eq!(result?,"");}
        Ok(())
    }
}
