//! 仅在已取得同目录服务锁并复核启用记录后轮换归属。交接依据有界，损坏时不扩大权限。
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Owners {
    installation: u16,
    pub current: String,
    pub previous: Vec<String>,
}

fn valid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == value)
}

impl Owners {
    #[cfg(test)]
    pub(super) fn test(installation: u16, current: &str) -> Self {
        Self {
            installation,
            current: current.into(),
            previous: vec![],
        }
    }
    pub fn begin(dir: &Path, installation: u16) -> Result<Self> {
        if installation == 0
            || fs::read_to_string(dir.join("enabled")).ok().as_deref()
                != Some(&installation.to_string())
        {
            return Err("本轮启用记录已变更。".into());
        }
        let path = dir.join("handoff.json");
        let mut previous = Vec::new();
        if let Ok(old) = fs::read_to_string(dir.join("owner"))
            && valid(&old)
        {
            match fs::read(&path) {
                Ok(data) if data.len() < 1024 => {
                    if let Ok(record) = serde_json::from_slice::<Self>(&data)
                        && record.installation == installation
                        && valid(&record.current)
                        && record.previous.len() <= 8
                        && record.previous.iter().all(|s| valid(s))
                    {
                        if record.current == old {
                            previous = record.previous;
                            if previous.len() < 8 {
                                previous.push(old)
                            }
                        } else if record.previous.last() == Some(&old) {
                            // 已写交接日志、尚未写新归属即退出。
                            previous = record.previous;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => previous.push(old),
                _ => {}
            }
        }
        let owners = Self {
            installation,
            current: Uuid::new_v4().to_string(),
            previous,
        };
        owners.persist(dir)?;
        storage::atomic_write(&dir.join("owner"), owners.current.as_bytes())
            .map_err(|_| "写入归属失败。")?;
        Ok(owners)
    }

    fn persist(&self, dir: &Path) -> Result<()> {
        storage::atomic_write(
            &dir.join("handoff.json"),
            &serde_json::to_vec(self).map_err(|_| "交接记录无效。")?,
        )
        .map_err(|_| "交接记录写入失败。".into())
    }

    pub fn confirmed(&mut self, dir: &Path) -> Result<()> {
        if !self.previous.is_empty() {
            self.previous.clear();
            self.persist(dir)?;
        }
        Ok(())
    }
}

#[test]
fn interrupted_handoffs_are_bounded() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("enabled"), "9").unwrap();
    assert!(Owners::begin(dir, 8).is_err());
    let a = Owners::begin(dir, 9).unwrap();
    let b = Owners::begin(dir, 9).unwrap();
    let mut c = Owners::begin(dir, 9).unwrap();
    assert_eq!(c.previous, vec![a.current, b.current]);
    c.confirmed(dir).unwrap();
    assert_eq!(Owners::begin(dir, 9).unwrap().previous, vec![c.current]);
    fs::write(dir.join("handoff.json"), "bad").unwrap();
    assert!(Owners::begin(dir, 9).unwrap().previous.is_empty());
}
