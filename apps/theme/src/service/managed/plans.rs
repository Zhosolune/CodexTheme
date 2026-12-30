//! 每文档双世界清单。复用主题调度和长连接，按文档独立确认两侧租约。
use super::*;

const WORLD_JS: &str = include_str!("plans/world.mjs");
const VIEW_JS: &str = include_str!("plans/view.mjs");
const CARD_JS: &str = include_str!("plans/card.mjs");

fn api() -> &'static str {
    #[cfg(test)]
    if std::env::var("THEME_TEST_PLAN").as_deref() != Ok("production") {
        return "__themePlanTrial";
    }
    "__codexThemePlans"
}

pub(super) fn production() -> bool {
    api() == "__codexThemePlans"
}

// 默认侧只接收白名单投影器，隔离侧才有渲染、恢复和绑定操作。
fn source(epoch: Uuid, default: bool, guard: Value) -> String {
    #[cfg(test)]
    if api() == "__themePlanTrial" {
        let body = include_str!("../../../../../tests/plan-world.mjs")
            .split_once("export function ")
            .unwrap()
            .1;
        let receive = std::env::var("THEME_TEST_PLAN").as_deref() != Ok("lease");
        return format!("(function {body})('{epoch}',{default},{receive},{guard})");
    }
    let world = WORLD_JS.replace("export function ", "function ");
    let view = if default {
        "null".into()
    } else {
        let view = VIEW_JS.replace("export function ", "function ");
        let card = CARD_JS.replace("export function ", "function ");
        format!("(epoch,alive)=>({view})(epoch,alive,{card})")
    };
    format!("({world})('{epoch}',{guard},{view})")
}

/// 实例受唯一执行上下文和独立随机代次约束，不向默认世界透露面板通道。
pub(super) struct Pair {
    pub(super) epoch: Uuid,
    isolated: String,
    main: String,
    serial: u64,
    pending: Option<Confirmations>,
}

// 每个文档最多一轮，顺序固定为隔离侧、默认侧。期限和会话校验由 Hub 统一负责。
struct Confirmations {
    ids: [u64; 2],
    accepted: [bool; 2],
}

impl Session {
    // 迟到的查询只交给原始文档的隔离世界，页面还会核对查询序号和已挂载的回复键。
    pub(super) fn restore_plans(&mut self) {
        let Some(history) = &self.history else { return };
        for (page, epoch, id, rows) in history.answers.try_iter() {
            let Some(pair) = self.docs.get(&page.target).and_then(|d| d.plans.as_ref()) else {
                continue;
            };
            if pair.epoch != epoch || !self.plan_current(&page, pair) {
                continue;
            }
            let script = format!("window.__codexThemePlans?.restore('{epoch}',{id},{rows})");
            let _ = self.hub.request(
                &page,
                "Runtime.evaluate",
                json!({"uniqueContextId":pair.isolated,"expression":script,"returnByValue":true}),
                false,
            );
        }
    }

    // 等待期间可能换页。仅在文档及两个已核验上下文均未变化时接受应答。
    fn plan_current(&self, page: &Page, pair: &Pair) -> bool {
        self.docs.get(&page.target).is_some_and(|d| {
            d.page == *page
                && d.world.as_ref().is_some_and(|w| {
                    w.unique == pair.isolated
                        && d.defaults
                            .get(&w.frame)
                            .is_some_and(|m| m.unique == pair.main)
                })
        })
    }

    fn plan_call(&mut self, page: &Page, unique: &str, script: &str) -> Value {
        self.call(
            page,
            "Runtime.evaluate",
            json!({
                "expression":script,"uniqueContextId":unique,"returnByValue":true
            }),
            true,
        )
        .map(|mut r| r["result"]["value"].take())
        .unwrap_or_default()
    }

    fn plan_close(&mut self, page: &Page, pair: &Pair) {
        let stop = format!("window.{}?.stop('{}')", api(), pair.epoch);
        for ctx in [&pair.main, &pair.isolated] {
            if self.hub.current(page) {
                self.plan_call(page, ctx, &stop);
            }
        }
    }

    fn take_plans(&mut self, page: &Page) -> Option<Pair> {
        self.docs
            .get_mut(&page.target)
            .filter(|d| d.page == *page)?
            .plans
            .take()
    }

    pub(super) fn plan_stop(&mut self, page: &Page) {
        if let Some(pair) = self.take_plans(page) {
            if let Some(wait) = &pair.pending {
                self.hub.cancel_batch(&wait.ids);
            }
            self.plan_close(page, &pair);
        }
    }

    // 重启仍撤销面板和绑定，只把两侧代次一致的清单留在原文档的短租约内。
    // 先暂停隔离侧的磁盘请求，默认世界继续投影通知，不向它传递服务归属。
    pub(super) fn park_plans(&mut self, page: &Page, owner: &str) -> bool {
        let Some(pair) = self.docs.get(&page.target).and_then(|d| d.plans.as_ref()) else {
            return false;
        };
        if !production() || !self.plan_current(page, pair) {
            return false;
        }
        let (epoch, serial) = (pair.epoch, pair.serial);
        let contexts = [pair.isolated.clone(), pair.main.clone()];
        for (ctx, token) in contexts.iter().zip([json!(owner), Value::Null]) {
            let script = format!("window.__codexThemePlans?.park('{epoch}',{serial},{token})");
            if self.plan_call(page, ctx, &script) != true {
                return false;
            }
        }
        if let Some(pair) = self.take_plans(page)
            && let Some(wait) = pair.pending
        {
            self.hub.cancel_batch(&wait.ids);
        }
        true
    }

    pub(super) fn plan_mode(&mut self, page: &Page, owners: &handoff::Owners, active: bool) {
        if !active {
            self.plan_stop(page);
            // 交接期间可能进入安全模式或关闭清单，立即撤销已知前任留下的配对。
            if owners.previous.is_empty() || !production() {
                return;
            }
        }
        #[cfg(test)]
        if fixture_url(&self.hub.host).is_none()
            || !matches!(
                std::env::var("THEME_TEST_PLAN").as_deref(),
                Ok("production" | "lease" | "receive" | "batch" | "async")
            )
        {
            return;
        }
        let Some(doc) = self
            .docs
            .get(&page.target)
            .filter(|d| d.page == *page && d.plans.is_none())
        else {
            return;
        };
        let Some(world) = &doc.world else { return };
        let Some(main) = doc.defaults.get(&world.frame) else {
            return;
        };
        let mut pair = Pair {
            epoch: Uuid::new_v4(),
            isolated: world.unique.clone(),
            main: main.unique.clone(),
            serial: 0,
            pending: None,
        };
        // 除同服务短断连外，只接管隔离侧主动交接、且属于本安装前任的原配对。
        let owner = &owners.current;
        let probe = format!(
            "window.{}?.resume({},{})",
            api(),
            json!(owner),
            json!(owners.previous)
        );
        let prior = self.plan_call(page, &pair.isolated, &probe);
        if let (Some(epoch), Some(serial)) = (
            prior[0].as_str().and_then(|s| Uuid::parse_str(s).ok()),
            prior[1].as_u64(),
        ) {
            pair.epoch = epoch;
            pair.serial = serial;
            let parked = prior[2] == true;
            let check = format!("window.{}?.matches('{epoch}',{serial},{parked})", api());
            if active
                && self.plan_current(page, &pair)
                && self.plan_call(page, &pair.main, &check) == true
                && self.plan_current(page, &pair)
            {
                self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
                // 先登记配对再恢复绑定投递，确保断开期间的通知能通过代次检查。
                if parked
                    && self.evaluate(page, "window.__codexThemePlans?.start()", true)
                        != Ok(Value::Bool(true))
                {
                    self.plan_stop(page);
                }
            } else {
                self.plan_close(page, &pair);
            }
            return;
        }
        if !active {
            return;
        }
        for (default, ctx) in [(false, &pair.isolated), (true, &pair.main)] {
            let guard = if default { Value::Null } else { json!(owner) };
            let script = source(pair.epoch, default, guard);
            if self.plan_call(page, ctx, &script) != true || !self.plan_current(page, &pair) {
                self.plan_close(page, &pair);
                return;
            }
        }
        self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
        if production()
            && self.evaluate(page, "window.__codexThemePlans?.start()", true)
                != Ok(Value::Bool(true))
        {
            self.plan_stop(page);
        }
    }

    /// 原生页或未挂载页继续走原续期路径，每批最多五对。
    pub(super) fn plan_batches(
        &mut self,
        pages: Vec<Page>,
        theme: &str,
    ) -> Result<(Vec<Page>, Option<Instant>)> {
        #[cfg(not(test))]
        let asynchronous = true;
        #[cfg(test)]
        let asynchronous = match std::env::var("THEME_TEST_PLAN").as_deref() {
            Ok("batch") => false,
            Ok("async" | "production") => true,
            _ => return Ok((pages, None)),
        };
        let mut ordinary = Vec::new();
        let mut timed_out_at = None;
        for group in pages.chunks(5) {
            let mut pairs = Vec::new();
            for page in group {
                if let Some(pair) = self.take_plans(page) {
                    // 异常长暂停后不得覆盖尚未完成的旧轮次，先撤销旧代次。
                    if pair.pending.is_some() {
                        self.abandon_plans(page, &pair);
                        ordinary.push(page.clone());
                        continue;
                    }
                    pairs.push((page, pair));
                } else {
                    ordinary.push(page.clone());
                }
            }
            if !pairs.is_empty()
                && let Some(sent) = self.renew_group(pairs, theme, asynchronous)?
            {
                timed_out_at.get_or_insert(sent);
            }
        }
        Ok((ordinary, timed_out_at))
    }

    // 两个相邻槽位对应同一文档的隔离侧和默认侧。应答只按 ID、页面和当前上下文匹配。
    fn renew_group(
        &mut self,
        mut pairs: Vec<(&Page, Pair)>,
        theme: &str,
        asynchronous: bool,
    ) -> Result<Option<Instant>> {
        #[cfg(test)]
        let faults = std::env::var_os("THEME_TEST_PLAN_FAULT").is_some();
        let mut calls = Vec::with_capacity(pairs.len() * 2);
        for (page, pair) in &mut pairs {
            pair.serial += 1;
            let renew = format!(
                "window.{}?.renew('{}',{})===true",
                api(),
                pair.epoch,
                pair.serial
            );
            for (ctx, expression) in [
                (&pair.isolated, format!("[{theme},{renew}]")),
                (&pair.main, renew),
            ] {
                #[allow(unused_mut)]
                let mut params =
                    json!({"uniqueContextId":ctx,"returnByValue":true,"expression":expression});
                // 只在故障夹具中允许页面延后给出应答，计时样本与串行版的请求内容相同。
                #[cfg(test)]
                if faults {
                    params["awaitPromise"] = json!(true);
                    params["expression"] = json!(format!(
                        "(v=>window.__trialAck?window.__trialAck(v):v)({expression})"
                    ));
                }
                calls.push(((*page).clone(), params));
            }
        }
        let sent = Instant::now();
        let end = sent + Duration::from_secs(4);
        let ids = self.hub.submit_batch(calls, end)?;
        if asynchronous {
            // 入队期间不驱动路由。返回主循环前将两个 ID 绑定到原文档，等待普通 Answer。
            for ((page, mut pair), ids) in pairs.into_iter().zip(ids.as_chunks::<2>().0) {
                pair.pending = Some(Confirmations {
                    ids: *ids,
                    accepted: [false; 2],
                });
                self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
            }
            return Ok(None);
        }
        let mut answers = vec![None; ids.len()];
        while Instant::now() < end
            && answers
                .iter()
                .enumerate()
                .any(|(i, a)| a.is_none() && self.hub.current(pairs[i / 2].0))
        {
            let Some(event) = self
                .hub
                .next(end.saturating_duration_since(Instant::now()))?
            else {
                break;
            };
            match event {
                Event::Answer(page, id, result) => {
                    if let Some(i) = ids.iter().position(|slot| *slot == id) {
                        let (expected, pair) = &pairs[i / 2];
                        if page == **expected && self.plan_current(expected, pair) {
                            answers[i] = Some(
                                result
                                    .map(|mut r| r["result"]["value"].take())
                                    .unwrap_or_default(),
                            );
                        } else {
                            answers[i] = Some(Value::Null);
                        }
                    }
                }
                other => self.process(other),
            }
        }
        let expired = Instant::now() >= end;
        self.hub.cancel_batch(&ids);
        let mut stops = Vec::new();
        for ((page, pair), ack) in pairs.into_iter().zip(answers.as_chunks::<2>().0) {
            if !self.hub.current(page) {
                continue;
            }
            let isolated = ack[0].as_ref().unwrap_or(&Value::Null);
            if isolated[0] == true
                && isolated[1] == true
                && ack[1].as_ref() == Some(&Value::Bool(true))
                && self.plan_current(page, &pair)
            {
                self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
            } else {
                // 单侧超时仅撤销本窗清单，不为其追加同步等待。只有主题明确失效才重挂。
                stops.extend(Self::stop_calls(page, &pair));
                if isolated[0] == false {
                    self.reset(page);
                }
            }
        }
        if !stops.is_empty() {
            // 撤销应答由正常事件循环消化。断连或队列已满时仍有独立的 20 秒失联清理。
            let _ = self
                .hub
                .submit_batch(stops, Instant::now() + Duration::from_secs(4));
        }
        Ok(expired.then_some(sent))
    }

    fn stop_calls(page: &Page, pair: &Pair) -> [(Page, Value); 2] {
        let stop = format!("window.{}?.stop('{}')", api(), pair.epoch);
        [&pair.main, &pair.isolated].map(|ctx| {
            (
                page.clone(),
                json!({"expression":stop,"uniqueContextId":ctx,"returnByValue":true}),
            )
        })
    }

    // 不在事件处理栈中同步调用页面，避免再次等待失效侧和递归处理应答。
    fn abandon_plans(&mut self, page: &Page, pair: &Pair) {
        if let Some(wait) = &pair.pending {
            self.hub.cancel_batch(&wait.ids);
        }
        if self.hub.current(page) {
            let _ = self.hub.submit_batch(
                Self::stop_calls(page, pair).into(),
                Instant::now() + Duration::from_secs(4),
            );
        }
    }

    /// 普通驱动和嵌套同步调用都可能先读到确认。只消费原页面、原配对的在途 ID。
    pub(super) fn plan_answer(&mut self, page: &Page, id: u64, result: Result<Value>) {
        let Some(pair) = self.docs.get(&page.target).and_then(|d| d.plans.as_ref()) else {
            return;
        };
        let Some(side) = pair
            .pending
            .as_ref()
            .and_then(|p| p.ids.iter().position(|&i| i == id))
        else {
            return;
        };
        let current = self.plan_current(page, pair);
        let Some(mut pair) = self.take_plans(page) else {
            return;
        };
        let value = result
            .map(|mut r| r["result"]["value"].take())
            .unwrap_or_default();
        let ok = if side == 0 {
            value[0] == true && value[1] == true
        } else {
            value == true
        };
        if !current || !ok {
            self.abandon_plans(page, &pair);
            if current && side == 0 && value[0] == false {
                self.reset(page);
            }
            return;
        }
        let wait = pair.pending.as_mut().unwrap();
        wait.accepted[side] = true;
        if wait.accepted == [true, true] {
            pair.pending = None
        }
        self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
    }

    // 隔离侧搭乘原有续期。独立获取两侧确认，试验故障不触发主题重挂。
    #[cfg(test)]
    pub(super) fn plan_renew(&mut self, page: &Page, theme: &str) -> bool {
        let Some(mut pair) = self.take_plans(page) else {
            return false;
        };
        pair.serial += 1;
        let renew = format!(
            "window.{}?.renew('{}',{})===true",
            api(),
            pair.epoch,
            pair.serial
        );
        let result = self.plan_call(page, &pair.isolated, &format!("[{theme},{renew}]"));
        let theme_ok = result.get(0) == Some(&Value::Bool(true));
        if theme_ok
            && result[1] == true
            && self.plan_current(page, &pair)
            && self.plan_call(page, &pair.main, &renew) == true
            && self.plan_current(page, &pair)
        {
            self.docs.get_mut(&page.target).unwrap().plans = Some(pair);
        } else {
            self.plan_close(page, &pair);
            if !theme_ok {
                self.reset(page);
            }
        }
        true
    }
}
