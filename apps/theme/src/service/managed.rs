//! 阶段 2 开发路径。只处理测试启动器创建的窗口，复用正式服务的面板、配置和维护逻辑。
use super::bridge::{Operation, Packet, State};
use super::*;
use crate::cdp::hub::{Event, Hub, Page};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{HashMap, VecDeque};

const WORLD: &str = "CodexTheme";
const BLOCK: usize = 256 * 1024;
const INVALID: &str = "受管页面上下文已变更。";

struct Context {
    id: u64,
    frame: String,
    unique: String,
}

struct Document {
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

struct Session {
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
    fn open(edge: &Instance, installation: u16) -> Result<Self> {
        let fixture = fixture_url(edge).ok_or(INVALID)?;
        let hub = Hub::connect(
            || Instance::attach(edge.pid, edge.port),
            installation,
            Some(fixture),
        )?;
        Ok(Self {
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
            Event::Attached(page) | Event::Navigated(_, page) => {
                if let Some(old) = self.docs.get(&page.target) {
                    self.forget(&old.page.clone());
                }
                self.docs.insert(
                    page.target.clone(),
                    Document {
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
            Event::Answer(..) => {}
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
        if let Some(ctx) = self.docs[&page.target].world.as_ref() {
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
        } else {
            let Some(data) = theme_core::font_bytes(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
                &job.font,
            ) else {
                return Ok(());
            };
            let len = data.len();
            job.data = Some(data);
            ("begin", len, None)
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

impl Channel for Session {
    // 内置目录已超过 2 MiB。按 UTF-8 边界拆分纯 JSON，不执行由片段拼接的脚本。
    fn catalog(&mut self, ids: &[String], owner: &str, entries: Vec<&Value>) -> Result<String> {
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
                for result in self.send(ids, request)? {
                    if result? != true {
                        return Err(INVALID.into());
                    }
                }
                part += 1;
                rest = tail;
            }
        }
        for id in ids {
            let page = self.docs.get(id).ok_or(INVALID)?.page.clone();
            self.directory(&page, owner)?;
        }
        Ok("sheet.catalogParts.flatMap(a=>JSON.parse(a.join('')))".into())
    }
    fn send(&mut self, ids: &[String], expression: String) -> Result<Vec<Result<Value>>> {
        let mut replies = Vec::new();
        for id in ids {
            let result = if let Some(doc) = self.docs.get(id) {
                self.evaluate(&doc.page.clone(), &expression, true)
            } else {
                Err(INVALID.into())
            };
            replies.push(result);
        }
        Ok(replies)
    }

    fn font(&mut self, id: &str, _owner: &str, font: &str) {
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
    next_check: Instant,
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

    fn push(&mut self, page: &Page, owner: &str, mut msg: Value) -> Result<()> {
        let doc = self.docs.get(&page.target).ok_or(INVALID)?;
        msg["scope"] = json!(doc.scope);
        msg["owner"] = json!(owner);
        let script =
            format!("window[Symbol.for('local.codex.theme.studio.sheet')]?.panel?.snapshot({msg})");
        if self.evaluate(page, &script, true)? != true {
            return Err(INVALID.into());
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
            next_check: Instant::now(),
            renew: Instant::now() + Duration::from_secs(6),
            healthy: false,
        })
    }

    fn refresh_all(&self, session: &mut Session) {
        for page in session.mounted() {
            session.reset(&page)
        }
    }

    fn deliver(&self, session: &mut Session, page: &Page, message: Value) {
        if session.push(page, &self.owners.current, message).is_err() {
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
                    session.font(&page.target, &self.owners.current, &id);
                    return;
                }
                Operation::Library { op } => {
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
        let ids = std::slice::from_ref(&page.target);
        // 注册上下文更换后重建本页控制器，避免沿用失效的请求编号和待确认操作。
        let reset = format!(
            "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];if(s?.owner==={}&&s.panel){{s.panel.dispose();delete s.panel;}}}})()",
            json!(owner)
        );
        session.evaluate(page, &reset, true)?;
        exchange(
            session,
            ids,
            owner,
            self.dir,
            &mut self.catalog,
            &mut self.controls,
        )?;
        session.push(page, owner, self.state.message())?;
        session.docs.get_mut(&page.target).ok_or(INVALID)?.mounted = true;
        Ok(())
    }

    fn tick(&mut self, session: &mut Session, installation: u16) -> Result<()> {
        if session.overflow {
            return Err("页面消息拥塞，重新同步。".into());
        }
        if self.next_check <= Instant::now() {
            self.controls(session);
            self.next_check = Instant::now() + Duration::from_millis(350);
        }
        for _ in 0..16 {
            let Some((page, packet)) = session.queue.pop_front() else {
                break;
            };
            self.handle(session, page, packet);
        }
        if self.renew <= Instant::now() {
            let script = format!(
                "(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];if(!s?.panel?.snapshot||s.disabled||!document.adoptedStyleSheets.includes(s))return false;return ({})?.active===true}})()",
                cdp::expression(&self.owners.current)
            );
            for page in session.mounted() {
                if session.evaluate(&page, &script, true) != Ok(Value::Bool(true)) {
                    session.reset(&page)
                }
            }
            self.renew = Instant::now() + Duration::from_secs(6);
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
            }
        }
        session.transfer(&self.owners.current)?;
        Ok(())
    }

    fn cycle(&mut self, session: &mut Session, installation: u16) -> Result<()> {
        let wait = if session.changed || !session.fonts.is_empty() || !session.queue.is_empty() {
            Duration::ZERO
        } else {
            self.next_check
                .min(self.renew)
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
        };
        if let Some(event) = session.hub.next(wait)? {
            session.process(event)
        }
        if session.retry.is_some_and(|at| at <= Instant::now()) {
            session.retry = None;
            session.changed = true
        }
        self.tick(session, installation)
    }
}

pub(super) fn run(edge: &Instance, dir: &Path, installation: u16) -> Result<()> {
    let mut driver = Driver::new(dir, installation)?;
    let mut session = Session::open(edge, installation)?;
    while dir.join("enabled").is_file() {
        driver.cycle(&mut session, installation)?;
    }
    let ids: Vec<_> = session.docs.keys().cloned().collect();
    for page in session.mounted() {
        session.register(&page, None)?;
        session.call(
            &page,
            "Runtime.removeBinding",
            json!({"name":"__codexThemeBridge"}),
            true,
        )?;
    }
    for result in session.send(&ids, cdp::restore(&driver.owners.current))? {
        if result?["restored"] != true {
            return Err("未取得页面清理应答。".into());
        }
    }
    drop(session);
    for name in ["owner", "ready", "handoff.json"] {
        let _ = fs::remove_file(dir.join(name));
    }
    Ok(())
}

/// 只接收隔离 Store 测试已经核实过的实例，验证连续两次挂载与默认世界只读诊断。
pub(crate) fn verify_store(
    client: Instance,
    root: &Path,
    owner: &str,
    installation: u16,
) -> Result<()> {
    let dir = root.join("resident");
    fs::create_dir(&dir).map_err(|_| "独立配置目录已被占用")?;
    fs::write(dir.join("owner"), owner).map_err(|_| "写入测试归属失败")?;
    fs::write(dir.join("choice"), "4").map_err(|_| "写入测试主题失败")?;
    let hub = Hub::connect(|| Ok(client), installation, None)?;
    let mut session = Session {
        registrations: HashMap::new(),
        retry: None,
        queue: VecDeque::new(),
        overflow: false,
        hub,
        docs: HashMap::new(),
        fonts: VecDeque::new(),
        changed: false,
    };
    let mut catalog = Catalog::default();
    let mut controls = Controls::default();
    let end = Instant::now() + Duration::from_secs(15);
    let mut ready = 0;
    while ready < 2 {
        if Instant::now() > end {
            return Err("独立 Store 未完成持久连接验活".into());
        }
        if let Some(event) = session.hub.next(Duration::from_millis(120))? {
            session.process(event)
        }
        let ids: Vec<_> = session.docs.keys().cloned().collect();
        if ids.is_empty() {
            continue;
        }
        if exchange(&mut session, &ids, owner, &dir, &mut catalog, &mut controls).is_ok()
            && crate::diagnostics::probe(&session.hub.host, &dir, installation)
                == Ok((ids.len(), "theme"))
        {
            ready += 1;
        } else {
            ready = 0
        }
    }
    let ids: Vec<_> = session.docs.keys().cloned().collect();
    let check =
        "typeof window[Symbol.for('local.codex.theme.studio.sheet')]==='undefined'".to_string();
    for result in cdp::send(&session.hub.host, &ids, check, true)? {
        assert_eq!(result?, true);
    }
    for result in session.send(&ids, cdp::restore(owner))? {
        assert_eq!(result?["restored"], true);
    }
    assert!(
        crate::diagnostics::probe(&session.hub.host, &dir, installation)
            .unwrap_err()
            .contains("缺少本轮面板")
    );
    Ok(())
}
