//! 设置页专用主题库。只接收包内容和枚举操作，不接收客户端提供的文件路径。
use crate::{Result, storage};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use theme_core::{package, theme::Rules};
use uuid::Uuid;

const LIMIT: usize = 64;

struct Pending {
    token: String,
    page: String,
    data: Vec<u8>,
    item: Value,
}

#[derive(Default)]
pub struct Catalog {
    dir: PathBuf,
    items: BTreeMap<String, Value>,
    pending: Option<Pending>,
    pub revision: u64,
}

fn entry(rules: &Rules, bytes: &[u8]) -> Result<Value> {
    let value = package::unpack(rules, bytes)?;
    let mut item = rules.entry(&value)?;
    item["id"] = json!(format!(
        "user-{}",
        value["meta"]["id"].as_str().ok_or("缺少标识")?
    ));
    item["family"] = json!("我的主题");
    Ok(item)
}

impl Catalog {
    /// 仅在启动时扫描一次，损坏的独立文件不影响其余配色。
    pub fn load(dir: &Path) -> Self {
        let mut catalog = Self {
            dir: dir.join("themes"),
            ..Self::default()
        };
        let Ok(list) = fs::read_dir(&catalog.dir) else {
            return catalog;
        };
        let Ok(rules) = Rules::new() else {
            return catalog;
        };
        let rules = rules.for_panel();
        for file in list.flatten() {
            if catalog.items.len() >= LIMIT {
                break;
            }
            if !file.file_type().is_ok_and(|t| t.is_file())
                || file.path().extension().is_none_or(|s| s != "cdtheme")
                || !file
                    .metadata()
                    .is_ok_and(|m| m.len() <= package::MAX_BYTES as u64)
            {
                continue;
            }
            if let Ok(bytes) = fs::read(file.path())
                && let Ok(item) = entry(&rules, &bytes)
            {
                let id = item["id"].as_str().unwrap();
                if file.file_name().to_str() == Some(&format!("{id}.cdtheme")) {
                    catalog.items.insert(id.into(), item);
                }
            }
        }
        catalog
    }

    /// 仅匹配已通过校验的个人主题。
    pub fn contains(&self, id: &str) -> bool {
        self.items.contains_key(id)
    }

    /// 首次挂载面板时发送已编译的个人主题。
    pub fn entries(&self) -> Vec<&Value> {
        self.items.values().collect()
    }

    /// 先校验并回显元数据，再由原页面确认写入。更新以清单标识为准，不根据显示名覆盖。
    pub fn request(&mut self, page: &str, op: &Value) -> Result<Value> {
        match op["action"].as_str() {
            Some("inspect") => {
                let encoded = op["data"]
                    .as_str()
                    .filter(|s| s.len() <= package::MAX_BYTES * 4 / 3 + 4)
                    .ok_or("主题包不能超过 512 KB。")?;
                let data = STANDARD.decode(encoded).map_err(|_| "主题包编码错误。")?;
                let item = entry(&Rules::new()?.for_panel(), &data)?;
                let id = item["id"].as_str().unwrap();
                let old = self.items.get(id);
                if old.is_none() && self.items.len() >= LIMIT {
                    return Err("已达到 64 套个人主题上限。".into());
                }
                let token = Uuid::new_v4().to_string();
                let response = json!({"token":token,"name":item["name"],"meta":item["meta"],"previous":old.map(|v|&v["name"])});
                self.pending = Some(Pending {
                    token,
                    page: page.into(),
                    data,
                    item,
                });
                Ok(response)
            }
            Some("install") => {
                let pending = self
                    .pending
                    .as_ref()
                    .filter(|p| p.page == page && op["token"] == p.token)
                    .ok_or("导入确认已过期，请重新选择文件。")?;
                let id = pending.item["id"].as_str().unwrap().to_owned();
                fs::create_dir_all(&self.dir)
                    .and_then(|_| {
                        storage::atomic_write(
                            &self.dir.join(format!("{id}.cdtheme")),
                            &pending.data,
                        )
                    })
                    .map_err(|_| "主题包写入失败，请检查目录权限。")?;
                self.items
                    .insert(id.clone(), self.pending.take().unwrap().item);
                self.revision += 1;
                Ok(json!({"installed":id}))
            }
            Some("remove") => {
                let id = op["id"]
                    .as_str()
                    .filter(|k| self.contains(k))
                    .ok_or("只能移除已导入的主题。")?;
                let path = self.dir.join(format!("{id}.cdtheme"));
                fs::remove_file(path).map_err(|_| "移除失败，请重试。")?;
                self.items.remove(id);
                self.pending = None;
                self.revision += 1;
                Ok(json!({"removed":id}))
            }
            _ => Err("未知主题库操作。".into()),
        }
    }
}

#[test]
fn personal_library_survives_restart_and_cannot_remove_builtins() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = Catalog::load(dir.path());
    let rules = Rules::new().unwrap();
    let data = json!({"name":"测试主题","meta":{"id":"one","version":"1.0.0"},"partial":true,
        "typography":{"ui":"google","body":"inter","code":"slab"},"colors":{"side":"#fafbf9"},"css":""});
    let bytes = package::pack(&rules, &data, false).unwrap();
    let check = library
        .request(
            "A",
            &json!({"action":"inspect","data":STANDARD.encode(bytes)}),
        )
        .unwrap();
    let install = json!({"action":"install","token":check["token"]});
    assert!(library.request("B", &install).is_err());
    assert!(library.entries().is_empty());
    library.request("A", &install).unwrap();
    assert!(library.request("A", &install).is_err());
    let mut loaded = Catalog::load(dir.path());
    assert!(loaded.contains("user-one"));
    assert!(
        loaded
            .request("A", &json!({"action":"remove","id":"4"}))
            .is_err()
    );
    loaded
        .request("A", &json!({"action":"remove","id":"user-one"}))
        .unwrap();
    assert!(Catalog::load(dir.path()).entries().is_empty());
}
