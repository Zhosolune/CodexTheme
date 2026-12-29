//! 有界工作队列。首条更新后最多等待半秒，终态、撤回、读屏和退出提前提交。
use super::*;
use crate::{cdp::hub::Page, wake::Notice};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Instant,
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Request {
    #[serde(rename = "read")]
    Read {
        host: String,
        thread: String,
        turns: Vec<String>,
        id: u32,
    },
    #[serde(rename = "save")]
    Save {
        host: String,
        thread: String,
        turn: String,
        plan: Vec<Step>,
        end: Option<String>,
    },
}

type Job = (Page, Uuid, String);
type Answer = (Page, Uuid, u32, Value);

/// 与 CDP 会话同寿，关闭发送端后等待余下写入完成。
pub(crate) struct History {
    pub(crate) notice: Notice,
    pub(crate) answers: Receiver<Answer>,
    send: Option<SyncSender<Job>>,
    task: Option<thread::JoinHandle<()>>,
}

impl History {
    /// 只从服务的 resident 路径推导安装根。页面无权指定路径、账号或 SQL。
    pub(crate) fn start(dir: &Path) -> Option<Self> {
        if !dir.ends_with(".local/resident") {
            return None;
        }
        let root = dir.parent()?.parent()?.to_path_buf();
        let notice = Notice::new().ok()?;
        let wake = notice.clone();
        let (send, recv) = mpsc::sync_channel(64);
        let (tx, answers) = mpsc::sync_channel(8);
        let task = thread::Builder::new()
            .name("task-plans".into())
            .spawn(move || {
                if let Some(account) = partition() {
                    run(root, account, recv, tx, wake)
                }
            })
            .ok()?;
        Some(Self {
            notice,
            answers,
            send: Some(send),
            task: Some(task),
        })
    }

    /// 过载时保留页面实时显示，禁止反向阻塞 CDP 线程。
    pub(crate) fn submit(&self, page: Page, epoch: Uuid, raw: &str) {
        if let Some(tx) = &self.send {
            let _ = tx.try_send((page, epoch, raw.into()));
        }
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.send.take();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

// 账号分区使用进程所属 Windows 用户的 SID 摘要，不接触客户端的登录凭据。
fn partition() -> Option<String> {
    use sha2::{Digest, Sha256};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetLengthSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = std::ptr::null_mut();
    let mut buf = [0usize; 64];
    let mut size = 0;
    // SAFETY: 缓冲区按指针大小对齐。成功时 Windows 返回的 SID 位于该缓冲区内，读取期间保持有效。
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            &mut size,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize);
        use base64::{Engine, engine::general_purpose::STANDARD};
        Some(STANDARD.encode(Sha256::digest(bytes)))
    }
}

fn run(
    root: PathBuf,
    account: String,
    recv: Receiver<Job>,
    answers: SyncSender<Answer>,
    wake: Notice,
) {
    let mut store = Store::default();
    let mut batch = Query {
        op: "save".into(),
        account,
        host: String::new(),
        thread: String::new(),
        turns: vec![],
        rows: vec![],
    };
    let mut deadline = Instant::now();
    let flush = |store: &mut Store, q: &mut Query| {
        if q.rows.is_empty() {
            return;
        }
        if store.execute(&root, q).is_err() {
            thread::sleep(Duration::from_millis(80));
            store.0 = None;
            let _ = store.execute(&root, q);
        }
        q.rows.clear();
    };
    loop {
        if Instant::now() >= deadline {
            flush(&mut store, &mut batch)
        }
        let job = if batch.rows.is_empty() {
            recv.recv().ok()
        } else {
            match recv.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(j) => Some(j),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => None,
            }
        };
        let Some((page, epoch, raw)) = job else { break };
        let Ok(req) = serde_json::from_str::<Request>(&raw) else {
            continue;
        };
        match req {
            Request::Read {
                host,
                thread,
                turns,
                id,
            } => {
                flush(&mut store, &mut batch);
                let q = Query {
                    op: "read".into(),
                    account: batch.account.clone(),
                    host,
                    thread,
                    turns,
                    rows: vec![],
                };
                let data = store.execute(&root, &q).unwrap_or(Value::Null);
                if answers.try_send((page, epoch, id, data)).is_ok() {
                    wake.notify();
                }
            }
            Request::Save {
                host,
                thread,
                turn,
                plan,
                end,
            } => {
                let row = Row {
                    turn,
                    plan,
                    end,
                    revision: 1,
                };
                if !valid(&host, 64) || !valid(&thread, 100) || row.check().is_err() {
                    continue;
                }
                if batch.host != host || batch.thread != thread {
                    flush(&mut store, &mut batch)
                }
                if batch.rows.is_empty() {
                    deadline = Instant::now() + Duration::from_millis(500);
                    batch.host = host;
                    batch.thread = thread;
                }
                let now = row.end.is_some() || row.plan.is_empty();
                batch.rows.retain(|r| r.turn != row.turn);
                batch.rows.push(row);
                if now || batch.rows.len() >= 32 {
                    flush(&mut store, &mut batch)
                }
            }
        }
    }
    flush(&mut store, &mut batch);
}
