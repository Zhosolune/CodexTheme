//! 只保存管理窗口主动运行的脱敏报告。安装前预检和命令行诊断仍然只读。
use super::{Report, installer};
use rusqlite::Connection;
use std::{fs, os::windows::fs::MetadataExt, path::Path, time::Duration};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const LIMIT: usize = 20;

fn local_time() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: t 在调用期间可写。
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

impl Report {
    pub(super) fn diagnose(root: &Path) -> Self {
        let report = match installer::diagnose(root, true) {
            Ok(value) => Self::from_checks(&value),
            Err(reason) => Self {
                text: format!("诊断未完成\r\n\r\n{reason}"),
                error: true,
                ..Self::default()
            },
        };
        report.record(root)
    }

    fn record(mut self, root: &Path) -> Self {
        self.text = format!("{}   ·   {}", local_time(), self.text);
        match save(root, &self.text) {
            Ok(previous) => self.older = previous,
            Err(_) => self.unsaved = true,
        }
        self
    }

    pub(super) fn at(&self, index: usize) -> &str {
        match index {
            0 => &self.text,
            n => self.older.get(n - 1).unwrap_or(&self.text),
        }
    }
}

// 管理器和安装包可同时打开。写入、裁剪与读取使用同一事务，按写入顺序区分同秒报告。
fn save(root: &Path, text: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let dir = root.join(".local");
    let path = dir.join("diagnostics.db");
    if fs::symlink_metadata(&dir)?.file_attributes() & 0x400 != 0 {
        return Err("诊断目录无效".into());
    }
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("诊断文件无效".into()),
    }
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_millis(500))?;
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS reports(id INTEGER PRIMARY KEY, body TEXT NOT NULL)",
    )?;
    tx.execute("INSERT INTO reports(body) VALUES (?)", [text])?;
    tx.execute(
        "DELETE FROM reports WHERE id NOT IN (SELECT id FROM reports ORDER BY id DESC LIMIT ?)",
        [LIMIT],
    )?;
    let older = tx
        .prepare("SELECT body FROM reports ORDER BY id DESC LIMIT ? OFFSET 1")?
        .query_map([LIMIT - 1], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    tx.commit()?;
    Ok(older)
}

#[test]
fn timestamp_and_retention_survive_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".local");
    fs::create_dir(&dir).unwrap();
    for i in 0..=LIMIT {
        let report = Report {
            text: format!("报告 {i}"),
            ..Report::default()
        }
        .record(tmp.path());
        assert!(!report.unsaved);
        assert!(report.text.starts_with(&local_time()[..10]));
        assert_eq!(report.text.chars().nth(19), Some(' '));
        assert_eq!(report.older.len(), i.min(LIMIT - 1));
        if i > 0 {
            assert!(report.at(1).ends_with(&format!("报告 {}", i - 1)));
        }
    }
    let db = Connection::open(dir.join("diagnostics.db")).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM reports", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        LIMIT
    );
    drop(db);
    let path = dir.join("diagnostics.db");
    fs::write(&path, b"broken").unwrap();
    let report = Report::diagnose(tmp.path());
    assert!(report.unsaved && report.text.contains("诊断未完成"));
    assert_eq!(fs::read(path).unwrap(), b"broken");
}
