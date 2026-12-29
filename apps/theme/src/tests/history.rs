//! 仅供独立 Edge 测试宿主的管道试验。由采样线程串行访问，不在服务主循环读写文件。
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    step: String,
    status: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    turn: String,
    revision: i64,
    plan: Vec<Step>,
    end: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    op: String,
    account: String,
    host: String,
    thread: String,
    #[serde(default)]
    rows: Vec<Row>,
    #[serde(default)]
    turns: Vec<String>,
}

fn valid(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count() <= n
}

impl Row {
    // 空计划作为删除标记，保留版本以拒绝迟到的旧快照。
    fn check(&self) -> Result<()> {
        if !valid(&self.turn, 100)
            || !(1..=9_007_199_254_740_991).contains(&self.revision)
            || self.plan.len() > 32
            || self.plan.is_empty() && self.end.is_some()
            || !matches!(
                self.end.as_deref(),
                None | Some("completed" | "interrupted" | "failed")
            )
            || !self.plan.iter().all(|s| {
                valid(&s.step, 512)
                    && matches!(s.status.as_str(), "completed" | "pending" | "inProgress")
            })
            || serde_json::to_vec(self)?.len() > 32768
        {
            return Err("快照无效".into());
        }
        Ok(())
    }
}

// 测试只接受驱动创建的安装根，拒绝指向其他位置的目录和已有文件链接。
fn open(root: &Path) -> Result<Connection> {
    use std::os::windows::fs::MetadataExt;
    let mut path = root.to_owned();
    for part in [".local", "data", "task-plans.db"] {
        path.push(part);
        if part != "task-plans.db" && !path.try_exists()? {
            fs::create_dir(&path)?;
        }
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_attributes() & 0x400 != 0 => return Err("拒绝重解析点".into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_millis(150))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(0..=1).contains(&version) {
        return Err("数据库版本不兼容".into());
    }
    db.execute_batch("PRAGMA synchronous=FULL;")?;
    if version == 0 {
        db.execute_batch(
            "
        BEGIN;
        CREATE TABLE plans(
          account TEXT NOT NULL, host TEXT NOT NULL, thread TEXT NOT NULL, turn TEXT NOT NULL,
          revision INTEGER NOT NULL, plan TEXT NOT NULL, terminal TEXT, updated_at INTEGER NOT NULL,
          PRIMARY KEY(account,host,thread,turn)
        ) WITHOUT ROWID;
        PRAGMA user_version=1;
        COMMIT;",
        )?;
    }
    Ok(db)
}

// 只读当前列表涉及的回复，不按整个历史库枚举，单次最多 32 条。
fn read(db: &Connection, q: &Query) -> Result<Value> {
    let mut stmt = db.prepare_cached(
        "SELECT revision,plan,terminal FROM plans
      WHERE account=? AND host=? AND thread=? AND turn=?",
    )?;
    let mut rows = Vec::new();
    for turn in &q.turns {
        if !valid(turn, 100) {
            return Err("回复无效".into());
        }
        let mut cursor = stmt.query(params![q.account, q.host, q.thread, turn])?;
        if let Some(r) = cursor.next()? {
            let row = Row {
                turn: turn.clone(),
                revision: r.get(0)?,
                plan: serde_json::from_str(&r.get::<_, String>(1)?)?,
                end: r.get(2)?,
            };
            row.check()?;
            rows.push(row);
        }
    }
    Ok(json!(rows))
}

// 一次提交同一会话内的多轮变更。重复包、同版本冲突和已结束轮次均不回退。
fn write(db: &mut Connection, q: &Query) -> Result<Value> {
    let tx = db.transaction()?;
    let mut changed = 0;
    for row in &q.rows {
        row.check()?;
        changed += tx
            .prepare_cached(
                "INSERT INTO plans VALUES(?,?,?,?,?,?,?,unixepoch())
            ON CONFLICT(account,host,thread,turn) DO UPDATE SET revision=excluded.revision,
            plan=excluded.plan, terminal=excluded.terminal, updated_at=excluded.updated_at
            WHERE plans.terminal IS NULL AND excluded.revision>plans.revision",
            )?
            .execute(params![
                q.account,
                q.host,
                q.thread,
                row.turn,
                row.revision,
                serde_json::to_string(&row.plan)?,
                row.end
            ])?;
    }
    if q.op == "hold" {
        // 通知父进程事务已打开。由它终止本轮专属测试子进程，超时自动回滚。
        tx.cache_flush()?;
        eprintln!("HISTORY_HOLD");
        std::thread::sleep(std::time::Duration::from_secs(10));
        return Err("未触发中断".into());
    }
    tx.commit()?;
    Ok(json!(changed))
}

#[derive(Default)]
pub(super) struct Trial(Option<Connection>);
impl Trial {
    fn run(&mut self, root: &Path, request: &str) -> Result<Value> {
        if request.len() > 1_100_000 {
            return Err("请求过长".into());
        }
        let q: Query = serde_json::from_str(request)?;
        if !valid(&q.account, 100)
            || !valid(&q.host, 64)
            || !valid(&q.thread, 100)
            || q.rows.len() > 32
            || q.turns.len() > 32
        {
            return Err("请求无效".into());
        }
        if self.0.is_none() {
            self.0 = Some(open(root)?)
        }
        let db = self.0.as_mut().unwrap();
        match q.op.as_str() {
            "read" if q.rows.is_empty() => read(db, &q),
            "write" | "hold" if q.turns.is_empty() && !q.rows.is_empty() => write(db, &q),
            _ => Err("未知操作".into()),
        }
    }

    /// 仅在测试进程的专用管道应答。失败时不输出参数、路径或数据库内容。
    pub(super) fn reply(&mut self, request: &str) {
        let start = Instant::now();
        let result = self.run(&super::folder(), request);
        let us = start.elapsed().as_micros();
        let reply = match result {
            Ok(data) => json!({"us":us,"data":data}),
            Err(_) => json!({"us":us,"error":true}),
        };
        eprintln!("HISTORY_REPLY {reply}");
    }
}

// 复用事务入口验证磁盘异常，不向其他用户路径回退。
#[test]
fn history_busy_retry() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut trial = Trial::default();
    let db = open(root.path())?;
    let body=json!({"account":"本地","host":"local","thread":"会话","op":"write",
        "rows":[{"turn":"一","revision":1,"plan":[{"step":"引号 ' 与换行\n测试","status":"completed"}],"end":"completed"}]}).to_string();
    db.execute_batch("BEGIN IMMEDIATE")?;
    assert!(trial.run(root.path(), &body).is_err());
    db.execute_batch("ROLLBACK")?;
    assert_eq!(trial.run(root.path(), &body)?, 1);
    assert_eq!(trial.run(root.path(), &body)?, 0);
    let content: String = db.query_row("SELECT plan FROM plans", [], |r| r.get(0))?;
    assert_eq!(
        serde_json::from_str::<Vec<Step>>(&content)?[0].step,
        "引号 ' 与换行\n测试"
    );
    Ok(())
}

#[test]
fn history_unavailable_directory() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join(".local");
    fs::create_dir(&dir)?;
    fs::write(dir.join("data"), b"existing")?;
    assert!(open(root.path()).is_err());
    assert_eq!(fs::read(dir.join("data"))?, b"existing");
    Ok(())
}

#[test]
fn history_invalid_database() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join(".local/data/task-plans.db");
    let db = open(root.path())?;
    db.execute_batch("PRAGMA user_version=2;")?;
    drop(db);
    let original = fs::read(&path)?;
    assert!(open(root.path()).is_err());
    assert_eq!(fs::read(&path)?, original);
    fs::write(&path, b"invalid database")?;
    assert!(open(root.path()).is_err());
    assert_eq!(fs::read(path)?, b"invalid database");
    Ok(())
}
