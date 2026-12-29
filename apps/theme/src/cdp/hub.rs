//! 持久浏览器连接与扁平会话路由。服务线程持有路由表，I/O 线程只处理有界收发。
use super::{CONNECT, REJECTED, TIMEOUT, target_allowed, valid_id};
use crate::{Result, windows::Instance};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{Ipv4Addr, TcpStream},
    os::windows::io::BorrowedHandle,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
mod transport;

const BUSY: &str = "连接队列繁忙，请稍后重试。";
const STALE: &str = "受管文档已失效。";
const LIMIT: usize = 96;
const REQUEST: Duration = Duration::from_secs(4);
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// 连接失败后回收旧线程并退避。每次重试重新调用实例发现，不缓存端口。
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Link {
    pub(crate) active: Option<Hub>,
    retry: Option<Instant>,
    failures: u32,
}

#[cfg(test)]
impl Link {
    pub(crate) fn poll(
        &mut self,
        discover: impl FnOnce() -> Result<Instance>,
        installation: u16,
        #[cfg(test)] fixture: Option<String>,
        timeout: Duration,
    ) -> Result<Option<Event>> {
        if self.retry.is_some_and(|at| Instant::now() < at) {
            return Ok(None);
        }
        let result = (|| {
            if self.active.is_none() {
                self.active = Some(Hub::connect(
                    discover,
                    installation,
                    #[cfg(test)]
                    fixture,
                )?);
            }
            self.active.as_mut().unwrap().next(timeout)
        })();
        match &result {
            Err(_) => {
                self.active = None;
                self.retry =
                    Some(Instant::now() + Duration::from_millis(200 << self.failures.min(4)));
                self.failures = self.failures.saturating_add(1);
            }
            Ok(Some(_)) => {
                self.failures = 0;
                self.retry = None;
            }
            Ok(None) => {}
        }
        result
    }
}

/// 调用方只持有本次连接和当前文档的路由凭据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Page {
    connection: u64,
    document: u64,
    pub(crate) target: String,
    session: String,
}

/// 浏览器与页面的失效范围分开，单页异常不关闭其他会话。
#[derive(Debug)]
pub(crate) enum Event {
    Attached(Page),
    Removed(Page),
    Navigated(Page, Page),
    Notice(Page, String, Value),
    Answer(Page, u64, Result<Value>),
}

enum Action {
    Registration(Page),
    Discover,
    Attach(String),
    Detach,
    Request(Page),
}

struct Pending {
    action: Action,
    deadline: Instant,
    live: Arc<AtomicBool>,
}
impl Pending {
    fn cancel(&self) {
        self.live.store(false, Ordering::Release);
    }
}

/// 仅接受上游按安装身份发现的当前实例。每次重连均要求调用方重新发现。
pub(crate) struct Hub {
    wire: transport::Transport,
    pub(crate) host: Instance,
    generation: u64,
    serial: u64,
    pages: HashMap<String, Page>,
    attaching: HashMap<String, u64>,
    pending: HashMap<u64, Pending>,
    #[cfg(test)]
    fixture: Option<String>,
}

impl Hub {
    pub(crate) fn connect(
        discover: impl FnOnce() -> Result<Instance>,
        installation: u16,
        #[cfg(test)] fixture: Option<String>,
    ) -> Result<Self> {
        let host = discover()?;
        let wire = transport::Transport::connect(&host, installation)?;
        let mut hub = Self {
            wire,
            host,
            generation: GENERATION.fetch_add(1, Ordering::Relaxed),
            serial: 0,
            pages: HashMap::new(),
            attaching: HashMap::new(),
            pending: HashMap::new(),
            #[cfg(test)]
            fixture,
        };
        hub.queue(
            Action::Discover,
            "Target.setDiscoverTargets",
            json!({"discover":true}),
            true,
            REQUEST,
        )?;
        Ok(hub)
    }

    fn sequence(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn queue(
        &mut self,
        action: Action,
        method: &str,
        params: Value,
        urgent: bool,
        timeout: Duration,
    ) -> Result<u64> {
        if self.pending.len() >= if urgent { LIMIT } else { LIMIT - 16 } {
            return Err(BUSY.into());
        }
        let id = self.sequence();
        let mut body = json!({"id":id,"method":method});
        body["params"] = params;
        if let Action::Request(page) | Action::Registration(page) = &action {
            if !self.current(page) {
                return Err(STALE.into());
            }
            body["sessionId"] = json!(page.session);
        }
        let deadline = Instant::now() + timeout;
        let live = Arc::new(AtomicBool::new(true));
        self.wire
            .send(body.to_string(), urgent, deadline, live.clone())?;
        self.pending.insert(
            id,
            Pending {
                action,
                deadline,
                live,
            },
        );
        Ok(id)
    }

    /// 仅供服务内部发送固定方法。页面消息不参与选择协议命令和会话。
    pub(crate) fn request(
        &mut self,
        page: &Page,
        method: &str,
        params: Value,
        urgent: bool,
    ) -> Result<u64> {
        self.queue(
            if matches!(
                method,
                "Page.addScriptToEvaluateOnNewDocument"
                    | "Page.removeScriptToEvaluateOnNewDocument"
            ) {
                Action::Registration(page.clone())
            } else {
                Action::Request(page.clone())
            },
            method,
            params,
            urgent,
            REQUEST,
        )
    }

    /// 仅供隔离试验，先校验整批，再按独立命令 ID 和会话注册同一截止时间。
    #[cfg(test)]
    pub(crate) fn trial_submit(
        &mut self,
        calls: Vec<(Page, Value)>,
        deadline: Instant,
    ) -> Result<Vec<u64>> {
        if calls.is_empty() || calls.len() > 10 || self.pending.len() + calls.len() > LIMIT {
            return Err(BUSY.into());
        }
        if calls.iter().any(|(page, _)| !self.current(page)) || deadline <= Instant::now() {
            return Err(STALE.into());
        }
        let mut slots = Vec::with_capacity(calls.len());
        let mut frames = Vec::with_capacity(calls.len());
        for (page, params) in calls {
            let id = self.sequence();
            let live = Arc::new(AtomicBool::new(true));
            let body = json!({"id":id,"method":"Runtime.evaluate","sessionId":page.session,"params":params});
            frames.push((body.to_string(), live.clone()));
            slots.push((
                id,
                Pending {
                    action: Action::Request(page),
                    deadline,
                    live,
                },
            ));
        }
        self.wire.trial_send(frames, deadline)?;
        let ids = slots.iter().map(|(id, _)| *id).collect();
        self.pending.extend(slots);
        Ok(ids)
    }

    /// 放弃尚未确认的命令，迟到应答沿用 Hub 的未知 ID 丢弃规则。
    #[cfg(test)]
    pub(crate) fn trial_cancel(&mut self, ids: &[u64]) {
        for id in ids {
            if let Some(slot) = self.pending.remove(id) {
                slot.cancel();
            }
        }
    }

    pub(crate) fn current(&self, page: &Page) -> bool {
        page.connection == self.generation
            && self.pages.get(&page.target) == Some(page)
            && self.host.running()
    }

    // 注册项归属会话，跨同一会话导航后仍需回收已发出的脚本编号。
    pub(crate) fn same_session(&self, page: &Page) -> bool {
        page.connection == self.generation
            && self
                .pages
                .get(&page.target)
                .is_some_and(|q| q.session == page.session)
    }

    // 统一发现列表和事件里的标识字段，复用生产白名单。
    pub(crate) fn allowed(&self, id: &str, kind: &Value, url: &Value) -> bool {
        #[cfg(test)]
        if let Some(fixture) = &self.fixture {
            return kind == "page" && url == fixture && valid_id(&json!(id));
        }
        target_allowed(&json!({"id":id,"type":kind,"url":url}))
    }

    fn attach(&mut self, target: &str) -> Result<()> {
        if self.pages.contains_key(target) || self.attaching.contains_key(target) {
            return Ok(());
        }
        let id = self.queue(
            Action::Attach(target.into()),
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
            false,
            REQUEST,
        )?;
        self.attaching.insert(target.into(), id);
        Ok(())
    }

    fn detach(&mut self, session: &str) -> Result<()> {
        self.queue(
            Action::Detach,
            "Target.detachFromTarget",
            json!({"sessionId":session}),
            true,
            REQUEST,
        )?;
        Ok(())
    }

    fn cancel(&mut self, page: &Page) {
        self.pending.retain(|_, p| {
            if matches!(&p.action,Action::Request(q) if q==page) {
                p.cancel();
                false
            } else {
                true
            }
        });
    }

    fn remove(&mut self, target: &str, detach: bool) -> Result<Option<Event>> {
        // 保留尚未返回的附加请求，以便迟到的会话可以立即分离。
        self.attaching.remove(target);
        let Some(old) = self.pages.remove(target) else {
            return Ok(None);
        };
        self.cancel(&old);
        if detach {
            self.detach(&old.session)?
        }
        Ok(Some(Event::Removed(old)))
    }

    fn answer(&mut self, id: u64, mut msg: Value) -> Result<Option<Event>> {
        let Some(pending) = self.pending.get(&id) else {
            return Ok(None);
        };
        let expected = match &pending.action {
            Action::Request(q) | Action::Registration(q) => Some(q.session.as_str()),
            _ => None,
        };
        if msg.get("sessionId").map(Value::as_str) != expected.map(Some) {
            return Ok(None);
        }
        let pending = self.pending.remove(&id).unwrap();
        if pending.deadline <= Instant::now() {
            return self.expired(pending, id);
        }
        let result = if msg.get("error").is_some()
            || !msg["result"].is_object()
            || msg["result"].get("exceptionDetails").is_some()
        {
            Err(REJECTED.to_owned())
        } else {
            Ok(msg["result"].take())
        };
        match pending.action {
            Action::Discover => {
                result?;
                Ok(None)
            }
            Action::Detach => {
                result?;
                Ok(None)
            }
            Action::Attach(target) => {
                let active = self.attaching.get(&target) == Some(&id);
                if active {
                    self.attaching.remove(&target);
                }
                // 目标可能已在发现与附加之间关闭。
                if !active && result.is_err() {
                    return Ok(None);
                }
                let result = result?;
                let s = &result["sessionId"];
                if !valid_id(s) || self.pages.values().any(|p| p.session == *s) {
                    return Err(CONNECT.into());
                }
                let session = s.as_str().unwrap().to_string();
                if !active {
                    self.detach(&session)?;
                    return Ok(None);
                }
                let page = Page {
                    connection: self.generation,
                    document: id,
                    target: target.clone(),
                    session,
                };
                self.pages.insert(target, page.clone());
                Ok(Some(Event::Attached(page)))
            }
            Action::Registration(page) => Ok(self
                .same_session(&page)
                .then_some(Event::Answer(page, id, result))),
            Action::Request(page) => Ok(self
                .current(&page)
                .then_some(Event::Answer(page, id, result))),
        }
    }

    fn expired(&self, pending: Pending, id: u64) -> Result<Option<Event>> {
        pending.cancel();
        match pending.action {
            Action::Request(page) => Ok(Some(Event::Answer(page, id, Err(TIMEOUT.into())))),
            // 未知的浏览器级附加结果可能遗留活跃会话，要求重新发现。
            _ => Err(TIMEOUT.into()),
        }
    }

    fn route(&mut self, mut msg: Value) -> Result<Option<Event>> {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            return self.answer(id, msg);
        }
        if !msg.is_object() || msg.get("id").is_some() {
            return Err(CONNECT.into());
        }
        let params = msg["params"].take();
        let method = msg["method"].as_str().unwrap_or_default();
        if msg.get("sessionId").is_none() {
            match method {
                "Target.targetCreated" | "Target.targetInfoChanged" => {
                    let info = &params["targetInfo"];
                    let Some(target) = info["targetId"].as_str() else {
                        return Ok(None);
                    };
                    if !self.allowed(target, &info["type"], &info["url"]) {
                        return self.remove(target, true);
                    }
                    self.attach(target)?;
                }
                "Target.targetDestroyed" | "Target.targetCrashed" => {
                    if let Some(target) = params["targetId"].as_str() {
                        return self.remove(target, false);
                    }
                }
                "Target.detachedFromTarget" => {
                    let old = self
                        .pages
                        .values()
                        .find(|q| q.session == params["sessionId"])
                        .cloned();
                    if let Some(old) = old {
                        return self.remove(&old.target, false);
                    }
                }
                _ => {}
            }
            return Ok(None);
        }
        let Some(old) = self
            .pages
            .values()
            .find(|q| q.session == msg["sessionId"])
            .cloned()
        else {
            return Ok(None);
        };
        if method == "Page.frameNavigated" {
            let frame = &params["frame"];
            if frame.get("parentId").is_some() {
                return Ok(None);
            }
            if !self.allowed(&old.target, &json!("page"), &frame["url"]) {
                return self.remove(&old.target, true);
            }
        }
        if matches!(
            method,
            "Runtime.executionContextsCleared" | "Page.frameNavigated"
        ) {
            self.cancel(&old);
            let new = Page {
                document: self.sequence(),
                ..old.clone()
            };
            self.pages.insert(new.target.clone(), new.clone());
            return Ok(Some(Event::Navigated(old, new)));
        }
        Ok(Some(Event::Notice(old, method.into(), params)))
    }

    /// 等待下一条有效事件。优先执行截止时间检查，避免持续的无关事件延长请求寿命。
    pub(crate) fn next(&mut self, timeout: Duration) -> Result<Option<Event>> {
        let end = Instant::now() + timeout;
        loop {
            let event = self.step(end, transport::Transport::receive)?;
            if event.is_some() || Instant::now() >= end {
                return Ok(event);
            }
        }
    }

    /// 主循环一次最多路由一条消息。已入队的消息不依赖通知次数，本机事件也可提前返回。
    pub(crate) fn poll(
        &mut self,
        timeout: Duration,
        wait: impl FnOnce([BorrowedHandle<'_>; 2], Duration) -> Result<()>,
    ) -> Result<Option<Event>> {
        self.step(Instant::now() + timeout, |wire, remaining| {
            let queued = wire.receive(Duration::ZERO)?;
            if queued.is_some() || remaining.is_zero() {
                return Ok(queued);
            }
            wait(wire.handles(), remaining)?;
            wire.receive(Duration::ZERO)
        })
    }

    // 同步命令与常驻调度复用同一套宿主、请求期限及路由检查。
    fn step(
        &mut self,
        end: Instant,
        receive: impl FnOnce(&transport::Transport, Duration) -> Result<Option<Value>>,
    ) -> Result<Option<Event>> {
        if !self.host.running() {
            return Err(CONNECT.into());
        }
        let mut until = end;
        if let Some((&id, first)) = self.pending.iter().min_by_key(|(_, p)| p.deadline) {
            if first.deadline <= Instant::now() {
                let p = self.pending.remove(&id).unwrap();
                return self.expired(p, id);
            }
            until = until.min(first.deadline);
        }
        match receive(&self.wire, until.saturating_duration_since(Instant::now()))? {
            Some(msg) => self.route(msg),
            None => Ok(None),
        }
    }
}
