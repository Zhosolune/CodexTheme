use std::{
    net::{Ipv4Addr, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tungstenite::{Message, client};

use crate::{Result, windows::Instance};

pub(crate) mod hub;

const SHEET: &str = include_str!("sheet.mjs");
const TIMEOUT: &str = "桌面窗口响应超时。";
const CONNECT: &str = "无法连接桌面窗口。";
const REJECTED: &str = "桌面端拒绝加载样式。";

/// 只接受 Codex 应用页和可以安全拼到固定 WebSocket 路径的目标 ID。
pub fn target_allowed(target: &Value) -> bool {
    target["type"] == "page"
        && valid_id(&target["id"])
        && target["url"]
            .as_str()
            .is_some_and(|url| url.split(['?', '#']).next() == Some("app://-/index.html"))
}

// 排除空标识、路径、查询参数和非 ASCII 字符。
fn valid_id(id: &Value) -> bool {
    id.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    })
}

/// 获取已核实的回环实例页面，禁用代理和重定向，忽略返回的任意调试地址。
pub fn targets(instance: &Instance, #[cfg(test)] fixture: Option<&str>) -> Result<Vec<String>> {
    if !instance.verified()? {
        return Err("未检测到受管进程的回环调试端口。".into());
    }
    const ERROR: &str = "无法获取桌面窗口。";
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_millis(1800)))
        .build();
    #[cfg(test)]
    sample::LISTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut response = ureq::Agent::new_with_config(config)
        .get(format!("http://127.0.0.1:{}/json/list", instance.port))
        .call()
        .map_err(|_| ERROR)?;
    if !response.status().is_success() {
        return Err(ERROR.into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| ERROR)?;
    let targets: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
    Ok(targets
        .into_iter()
        .filter(|target| {
            #[cfg(test)]
            if let Some(url) = fixture {
                return target["type"] == "page" && valid_id(&target["id"]) && target["url"] == url;
            }
            target_allowed(target)
        })
        .filter_map(|v| v["id"].as_str().map(String::from))
        .collect())
}

/// 创建或续期当前服务的样式表。
pub fn expression(owner: &str) -> String {
    let function = SHEET.replacen("export function", "function", 1);
    format!(r#"({function})("",{})"#, json!(owner))
}

/// 清理只撤销同一服务创建的样式表。
pub fn restore(owner: &str) -> String {
    let function = SHEET.replacen("export function", "function", 1);
    format!("({function})(null,{})", json!(owner))
}

// 一条连接只执行一次固定请求，按请求 ID 忽略无关事件。
fn evaluate(port: u16, id: &str, request: &str) -> Result<Value> {
    let timeout = Duration::from_secs(4);
    let end = Instant::now() + timeout;
    let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), timeout)
        .map_err(|_| CONNECT)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|_| CONNECT)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|_| CONNECT)?;
    let url = format!("ws://127.0.0.1:{port}/devtools/page/{id}");
    let (mut socket, _) = client(url, stream).map_err(|_| CONNECT)?;
    #[cfg(test)]
    sample::HANDSHAKES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    socket
        .send(Message::text(request.to_owned()))
        .map_err(|_| CONNECT)?;
    #[cfg(test)]
    sample::SENT.fetch_add(request.len() as u64, std::sync::atomic::Ordering::Relaxed);
    loop {
        let remaining = end.checked_duration_since(Instant::now()).ok_or(TIMEOUT)?;
        socket
            .get_ref()
            .set_read_timeout(Some(remaining))
            .map_err(|_| TIMEOUT)?;
        match socket.read().map_err(|_| "桌面连接已关闭或超时。")? {
            Message::Text(text) => {
                #[cfg(test)]
                sample::RECEIVED.fetch_add(text.len() as u64, std::sync::atomic::Ordering::Relaxed);
                let mut reply: Value = serde_json::from_str(&text).map_err(|_| REJECTED)?;
                if reply["id"] != 1 {
                    continue;
                }
                let _ = socket.close(None);
                if reply.get("error").is_some() || reply["result"].get("exceptionDetails").is_some()
                {
                    return Err(REJECTED.into());
                }
                return Ok(reply["result"]["result"]["value"].take());
            }
            Message::Close(_) => return Err("桌面连接已关闭。".into()),
            _ => {}
        }
    }
}

/// 同批窗口并发执行，受限于各连接超时，避免无响应的窗口拖延其余窗口续期。
pub fn send(
    instance: &Instance,
    ids: &[String],
    expression: String,
    probe: bool,
) -> Result<Vec<Result<Value>>> {
    if !instance.verified()? {
        return Err("未检测到受管进程的回环调试端口。".into());
    }
    let request = json!({"id":1,"method":"Runtime.evaluate","params":{
        "expression":expression,"awaitPromise":probe,"returnByValue":true
    }})
    .to_string();
    let mut results = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(12) {
        thread::scope(|scope| {
            let workers: Vec<_> = chunk
                .iter()
                .map(|id| scope.spawn(|| evaluate(instance.port, id, &request)))
                .collect();
            for worker in workers {
                results.push(worker.join().unwrap_or_else(|_| Err(CONNECT.into())));
            }
        });
    }
    Ok(results)
}

// 仅测试服务计数，独立探针属于其他进程。只统计应用载荷字节，不保存任何内容。
#[cfg(test)]
pub(crate) mod sample {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static LISTS: AtomicU64 = AtomicU64::new(0);
    pub static HANDSHAKES: AtomicU64 = AtomicU64::new(0);
    pub static HUB: AtomicU64 = AtomicU64::new(0);
    pub static SENT: AtomicU64 = AtomicU64::new(0);
    pub static RECEIVED: AtomicU64 = AtomicU64::new(0);
    // 仅用于隔离服务采样，统计 API 的返回原因，与 ETW 线程就绪分别报告。
    pub static LOCAL_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
    pub static LOCAL_SIGNALS: AtomicU64 = AtomicU64::new(0);

    pub fn snapshot() -> serde_json::Value {
        serde_json::json!({"lists": LISTS.load(Relaxed), "handshakes": HANDSHAKES.load(Relaxed),
            "hub": HUB.load(Relaxed),"sent": SENT.load(Relaxed), "received": RECEIVED.load(Relaxed),
            "localTimeouts":LOCAL_TIMEOUTS.load(Relaxed),"localSignals":LOCAL_SIGNALS.load(Relaxed)})
    }
}
