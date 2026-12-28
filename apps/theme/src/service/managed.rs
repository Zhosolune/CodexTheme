//! 阶段 2 开发路径。只处理测试启动器创建的窗口，复用正式服务的面板、配置和维护逻辑。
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
            hub,
            docs: HashMap::new(),
            fonts: VecDeque::new(),
            changed: false,
        })
    }

    fn forget(&mut self, page: &Page) {
        self.docs.remove(&page.target);
        self.fonts.retain(|job| job.page != *page);
        self.changed = true;
    }

    // 各次调用均驱动事件循环，导航和销毁立即取消本页任务。
    fn process(&mut self, event: Event) {
        match event {
            Event::Removed(page) => self.forget(&page),
            Event::Attached(page) | Event::Navigated(_, page) => {
                if let Some(old) = self.docs.get(&page.target) {
                    self.forget(&old.page.clone());
                }
                self.docs.insert(
                    page.target.clone(),
                    Document {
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
                if method == "Runtime.executionContextCreated" {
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
        while self.hub.current(page) {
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
        let parts = FILE_LABELS
            .split_once("// @directory-start")
            .and_then(|(_, s)| s.split_once("// @directory-end"))
            .ok_or(INVALID)?
            .0;
        let install = include_str!("directory.mjs").replace("// @directory-helpers", parts);
        let prepare=format!("(()=>{{const s=window[Symbol.for('local.codex.theme.studio.sheet')];
            if(s?.owner!=={}||s.panel)return false;
            s.stopDirectory?.();s.directoryEvent={name};
            s.stopDirectory=()=>{{document.dispatchEvent(new Event({name}+'-stop'));delete s.directoryEvent;delete s.stopDirectory;}};
            return true;}})()",json!(owner));
        if self.evaluate(page, &prepare, true)? != true {
            return Err(INVALID.into());
        }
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
            Ok(Value::Bool(true)) => self.changed = true,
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
            && !self.fonts.iter().any(|job| job.page == doc.page)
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

// 测试构建保留旧配置交换节奏，用同一驱动对照传输和挂载。阶段 3 再由事件取代定时拉取。
pub(super) fn run(edge: &Instance, dir: &Path, installation: u16) -> Result<()> {
    let mut session = Session::open(edge, installation)?;
    let owner = Uuid::new_v4().to_string();
    storage::atomic_write(&dir.join("owner"), owner.as_bytes())
        .map_err(|_| "无法写入本轮服务标记。")?;
    let mut controls = Controls::new(dir);
    let mut catalog = Catalog::load(dir);
    let mut next = Instant::now();
    let mut healthy = false;
    while dir.join("enabled").is_file() {
        let wait = if session.fonts.is_empty() {
            next.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
        } else {
            Duration::ZERO
        };
        if let Some(event) = session.hub.next(wait)? {
            session.process(event)
        }
        controls.tick(dir);
        let safe = dir.join("safe-mode").is_file();
        if safe != controls.safe {
            let revision = catalog.revision + 1;
            catalog = if safe {
                Catalog::default()
            } else {
                Catalog::load(dir)
            };
            catalog.revision = revision;
            controls.safe = safe;
            session.fonts.clear();
            session.changed = true;
        }
        if session.changed || Instant::now() >= next {
            session.changed = false;
            let ids: Vec<_> = session.docs.keys().cloned().collect();
            let reply = exchange(&mut session, &ids, &owner, dir, &mut catalog, &mut controls);
            if !healthy
                && reply.is_ok()
                && crate::diagnostics::probe(&session.hub.host, dir, installation).is_ok()
            {
                storage::atomic_write(
                    &dir.join("ready"),
                    format!("{owner} {}", release::CURRENT).as_bytes(),
                )
                .map_err(|_| "无法写入验活记录。")?;
                healthy = true;
            }
            next = Instant::now()
                + Duration::from_millis(if matches!(reply, Ok(false)) {
                    3000
                } else {
                    350
                });
        }
        session.transfer(&owner)?;
    }
    let ids: Vec<_> = session.docs.keys().cloned().collect();
    for result in session.send(&ids, cdp::restore(&owner))? {
        if result?["restored"] != true {
            return Err("未取得页面清理应答。".into());
        }
    }
    drop(session);
    for name in ["owner", "ready"] {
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
