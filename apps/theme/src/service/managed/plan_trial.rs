//! 隔离 Edge 双世界试验。复用服务原有调度，不接入正式安装、配置及主题协议。
use super::*;

const SOURCE: &str = include_str!("../../../../../tests/plan-world.mjs");

/// 实例受唯一执行上下文和独立随机代次约束，不向默认世界透露面板通道。
pub(super) struct Pair {
    epoch: Uuid,
    isolated: String,
    main: String,
    serial: u64,
}

impl Session {
    // 等待期间可能换页。仅在文档及两个已核验上下文均未变化时接受应答。
    fn trial_current(&self, page: &Page, pair: &Pair) -> bool {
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

    fn trial_call(&mut self, page: &Page, unique: &str, script: &str) -> Value {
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

    fn trial_close(&mut self, page: &Page, pair: &Pair) {
        let stop = format!("window.__themePlanTrial?.stop('{}')", pair.epoch);
        for ctx in [&pair.main, &pair.isolated] {
            if self.hub.current(page) {
                self.trial_call(page, ctx, &stop);
            }
        }
    }

    fn take_trial(&mut self, page: &Page) -> Option<Pair> {
        self.docs
            .get_mut(&page.target)
            .filter(|d| d.page == *page)?
            .trial
            .take()
    }

    pub(super) fn trial_stop(&mut self, page: &Page) {
        if let Some(pair) = self.take_trial(page) {
            self.trial_close(page, &pair);
        }
    }

    pub(super) fn trial_mode(&mut self, page: &Page, owner: &str, active: bool) {
        if !active {
            self.trial_stop(page);
            return;
        }
        let receive = match std::env::var("THEME_TEST_PLAN").as_deref() {
            Ok("lease") => false,
            Ok("receive" | "batch") => true,
            _ => return,
        };
        if fixture_url(&self.hub.host).is_none() {
            return;
        }
        let Some(doc) = self
            .docs
            .get(&page.target)
            .filter(|d| d.page == *page && d.trial.is_none())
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
        };
        // 同文档短断连仅恢复本服务持有的原配对，两侧代次及序号须完全一致。
        let probe = format!("window.__themePlanTrial?.resume({})", json!(owner));
        let prior = self.trial_call(page, &pair.isolated, &probe);
        if let (Some(epoch), Some(serial)) = (
            prior[0].as_str().and_then(|s| Uuid::parse_str(s).ok()),
            prior[1].as_u64(),
        ) {
            pair.epoch = epoch;
            pair.serial = serial;
            let check = format!("window.__themePlanTrial?.matches('{epoch}',{serial})");
            if self.trial_current(page, &pair)
                && self.trial_call(page, &pair.main, &check) == true
                && self.trial_current(page, &pair)
            {
                self.docs.get_mut(&page.target).unwrap().trial = Some(pair);
            } else {
                self.trial_close(page, &pair);
            }
            return;
        }
        let body = SOURCE.split_once("export function ").unwrap().1;
        for (default, ctx) in [(false, &pair.isolated), (true, &pair.main)] {
            let guard = if default { Value::Null } else { json!(owner) };
            let script = format!(
                "(function {body})('{}',{default},{receive},{guard})",
                pair.epoch
            );
            if self.trial_call(page, ctx, &script) != true || !self.trial_current(page, &pair) {
                self.trial_close(page, &pair);
                return;
            }
        }
        self.docs.get_mut(&page.target).unwrap().trial = Some(pair);
    }

    /// 原生页或未挂载页继续走原续期路径，合批仅处理已配对的隔离夹具。
    pub(super) fn trial_batches(
        &mut self,
        pages: Vec<Page>,
        theme: &str,
    ) -> Result<(Vec<Page>, Option<Instant>)> {
        if std::env::var("THEME_TEST_PLAN").as_deref() != Ok("batch") {
            return Ok((pages, None));
        }
        let mut ordinary = Vec::new();
        let mut timed_out_at = None;
        for group in pages.chunks(5) {
            let mut pairs = Vec::new();
            for page in group {
                if let Some(pair) = self.take_trial(page) {
                    pairs.push((page, pair));
                } else {
                    ordinary.push(page.clone());
                }
            }
            if !pairs.is_empty()
                && let Some(sent) = self.renew_group(pairs, theme)?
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
    ) -> Result<Option<Instant>> {
        let faults = std::env::var_os("THEME_TEST_PLAN_FAULT").is_some();
        let mut calls = Vec::with_capacity(pairs.len() * 2);
        for (page, pair) in &mut pairs {
            pair.serial += 1;
            let renew = format!(
                "window.__themePlanTrial?.renew('{}',{})===true",
                pair.epoch, pair.serial
            );
            for (ctx, expression) in [
                (&pair.isolated, format!("[{theme},{renew}]")),
                (&pair.main, renew),
            ] {
                let mut params =
                    json!({"uniqueContextId":ctx,"returnByValue":true,"expression":expression});
                // 只在故障夹具中允许页面延后给出应答，计时样本与串行版的请求内容相同。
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
        let ids = self.hub.trial_submit(calls, end)?;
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
                        if page == **expected && self.trial_current(expected, pair) {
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
        self.hub.trial_cancel(&ids);
        let mut stops = Vec::new();
        for ((page, pair), ack) in pairs.into_iter().zip(answers.as_chunks::<2>().0) {
            if !self.hub.current(page) {
                continue;
            }
            let isolated = ack[0].as_ref().unwrap_or(&Value::Null);
            if isolated[0] == true
                && isolated[1] == true
                && ack[1].as_ref() == Some(&Value::Bool(true))
                && self.trial_current(page, &pair)
            {
                self.docs.get_mut(&page.target).unwrap().trial = Some(pair);
            } else {
                // 单侧超时仅撤销本窗清单，不为其追加同步等待。只有主题明确失效才重挂。
                for ctx in [&pair.main, &pair.isolated] {
                    let stop = format!("window.__themePlanTrial?.stop('{}')", pair.epoch);
                    stops.push((
                        page.clone(),
                        json!({"expression":stop,"uniqueContextId":ctx,"returnByValue":true}),
                    ));
                }
                if isolated[0] == false {
                    self.reset(page);
                }
            }
        }
        if !stops.is_empty() {
            // 撤销应答由正常事件循环消化。断连或队列已满时仍有独立的 20 秒失联清理。
            let _ = self
                .hub
                .trial_submit(stops, Instant::now() + Duration::from_secs(4));
        }
        Ok(expired.then_some(sent))
    }

    // 隔离侧搭乘原有续期。独立获取两侧确认，试验故障不触发主题重挂。
    pub(super) fn trial_renew(&mut self, page: &Page, theme: &str) -> bool {
        let Some(mut pair) = self.take_trial(page) else {
            return false;
        };
        pair.serial += 1;
        let renew = format!(
            "window.__themePlanTrial?.renew('{}',{})===true",
            pair.epoch, pair.serial
        );
        let result = self.trial_call(page, &pair.isolated, &format!("[{theme},{renew}]"));
        let theme_ok = result.get(0) == Some(&Value::Bool(true));
        if theme_ok
            && result[1] == true
            && self.trial_current(page, &pair)
            && self.trial_call(page, &pair.main, &renew) == true
            && self.trial_current(page, &pair)
        {
            self.docs.get_mut(&page.target).unwrap().trial = Some(pair);
        } else {
            self.trial_close(page, &pair);
            if !theme_ok {
                self.reset(page);
            }
        }
        true
    }
}
