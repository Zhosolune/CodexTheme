use std::{fs, path::Path};
use uuid::Uuid;

/// 在同目录完整写入再替换，保留任何未能成功更新的原文件。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_file_name(format!("{}.tmp", Uuid::new_v4()));
    let result = fs::write(&temp, bytes).and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
