//! 只接受隔离主文档的固定命令。配置按接收顺序合并，成功落盘才发布新版本。
use super::preferences::{Preference, Preferences};
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Packet {
    pub owner: String,
    pub scope: String,
    pub id: u64,
    pub op: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub(super) enum Operation {
    SetTheme {
        id: String,
    },
    SetFont {
        theme: String,
        slot: String,
        font: String,
    },
    ResetFonts {
        theme: String,
    },
    SetPlans {
        enabled: bool,
    },
    SetPreference {
        key: Preference,
        enabled: bool,
    },
    RefreshPreferences {},
    SetWidth {
        mode: WidthMode,
    },
    Font {
        id: String,
    },
    Library {
        op: Library,
    },
    Maintenance {
        op: Maintenance,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Library {
    Inspect { data: String },
    Install { token: String },
    Cancel { token: String },
    Remove { id: String },
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "maintenance", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Maintenance {
    Check {},
    AutoCheck { on: bool },
    SafeMode { on: bool },
    Update { version: String },
}

fn defaults(catalog: &Catalog, id: &str) -> Result<Fonts> {
    static ENTRIES: LazyLock<Vec<Value>> =
        LazyLock::new(|| serde_json::from_str(BUILTINS).expect("内置主题"));
    let item = ENTRIES
        .iter()
        .chain(catalog.entries())
        .find(|entry| entry["id"] == id)
        .ok_or("主题已不可用。")?;
    if let Some(fonts) = item.get("typography").filter(|f| f.is_object()) {
        return serde_json::from_value(fonts.clone()).map_err(|_| "主题字体无效。".into());
    }
    let ui = if item["partial"] == true {
        "sarasa"
    } else {
        "google"
    };
    Ok(Fonts {
        ui: ui.into(),
        body: if item["serif"] == true { "serif" } else { ui }.into(),
        code: "mono".into(),
    })
}

pub(super) struct State {
    pub selected: Selection,
    pub plans: bool,
    preferences: Preferences,
    pub version: u64,
}

impl State {
    pub fn read(dir: &Path, catalog: &Catalog, safe: bool) -> Self {
        let selected = if safe {
            Selection {
                choice: "native".into(),
                last: "4".into(),
                fonts: BTreeMap::new(),
                conversation_width: ConversationWidth::default(),
            }
        } else {
            selection(dir, catalog)
        };
        Self {
            selected,
            preferences: if safe {
                Preferences::default()
            } else {
                Preferences::load(dir)
            },
            plans: !safe
                && match fs::read(dir.join("task-plans")) {
                    Ok(value) => value == b"on",
                    Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                },
            version: 0,
        }
    }

    pub fn message(&self) -> Value {
        // 旧版本严格校验 choice 字段，开关独立保存，仅在发送面板快照时合并。
        let mut state = json!({"version":self.version.to_string(),"selection":self.selected});
        state["selection"]["taskPlans"] = json!(self.plans);
        state["selection"]["preferences"] = json!(self.preferences);
        state
    }

    pub fn save(&mut self, dir: &Path, catalog: &Catalog, next: Selection) -> Result<bool> {
        if !next.valid(catalog) {
            return Err("主题选择或字体无效。".into());
        }
        if next == self.selected {
            return Ok(false);
        }
        let version = self.version.checked_add(1).ok_or("状态版本超限。")?;
        let data = serde_json::to_vec(&next).map_err(|_| "主题配置无效。")?;
        storage::atomic_write(&dir.join("choice"), &data)
            .map_err(|_| "保存失败，已恢复上次设置。")?;
        self.version = version;
        self.selected = next;
        Ok(true)
    }

    pub fn change(&mut self, dir: &Path, catalog: &Catalog, op: Operation) -> Result<bool> {
        let mut next = self.selected.clone();
        match op {
            Operation::SetPreference { key, enabled } => {
                let version = self.version.checked_add(1).ok_or("状态版本超限。")?;
                let changed = self.preferences.set(dir, key, enabled)?;
                if changed {
                    self.version = version;
                }
                return Ok(changed);
            }
            Operation::RefreshPreferences {} => {
                let version = self.version.checked_add(1).ok_or("状态版本超限。")?;
                let changed = self.preferences.refresh(dir);
                if changed {
                    self.version = version;
                }
                return Ok(changed);
            }
            Operation::SetTheme { id } => {
                if id != "native" {
                    next.last = id.clone();
                }
                next.choice = id;
            }
            Operation::SetPlans { enabled } => {
                if enabled == self.plans {
                    return Ok(false);
                }
                let version = self.version.checked_add(1).ok_or("状态版本超限。")?;
                storage::atomic_write(
                    &dir.join("task-plans"),
                    if enabled { b"on" } else { b"off" },
                )
                .map_err(|_| "保存清单设置失败，已恢复上次设置。")?;
                self.version = version;
                self.plans = enabled;
                return Ok(true);
            }
            Operation::SetWidth { mode } => next.conversation_width.mode = mode,
            Operation::ResetFonts { theme } => {
                if theme == "native" || (!valid(&theme) && !catalog.contains(&theme)) {
                    return Err("主题已不可用。".into());
                }
                next.fonts.remove(&theme);
            }
            Operation::SetFont { theme, slot, font } => {
                let mut fonts = match next.fonts.get(&theme) {
                    Some(f) => f.clone(),
                    None => defaults(catalog, &theme)?,
                };
                match slot.as_str() {
                    "ui" => fonts.ui = font,
                    "body" => fonts.body = font,
                    "code" => fonts.code = font,
                    _ => return Err("字体槽位无效。".into()),
                }
                next.fonts.insert(theme, fonts);
            }
            _ => return Err("无效的配置命令。".into()),
        }
        self.save(dir, catalog, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_theme_and_plans() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let catalog = Catalog::default();
        let mut state = State::read(dir, &catalog, false);
        for (choice, plans) in [
            ("native", true),
            ("4", true),
            ("4", false),
            ("native", false),
            ("native", true),
        ] {
            state
                .change(dir, &catalog, Operation::SetTheme { id: choice.into() })
                .unwrap();
            state
                .change(dir, &catalog, Operation::SetPlans { enabled: plans })
                .unwrap();
            let saved = State::read(dir, &catalog, false);
            assert_eq!(saved.selected.choice, choice);
            assert_eq!(saved.plans, plans);
        }
        let paused = State::read(dir, &catalog, true);
        assert!(!paused.plans);
        assert_eq!(paused.selected.choice, "native");
        assert!(State::read(dir, &catalog, false).plans);
    }

    #[test]
    fn plans_preserve_legacy_choice() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let catalog = Catalog::default();
        fs::write(dir.join("choice"), b"4").unwrap();
        let mut state = State::read(dir, &catalog, false);
        assert!(state.plans);
        state
            .change(dir, &catalog, Operation::SetPlans { enabled: false })
            .unwrap();
        assert_eq!(
            State::read(dir, &catalog, false).message()["selection"]["taskPlans"],
            false
        );
        assert_eq!(fs::read(dir.join("choice")).unwrap(), b"4");
        assert!(!State::read(dir, &catalog, true).plans);
    }

    #[test]
    fn merge_changes_and_reject_invalid_data() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let catalog = Catalog::default();
        let mut state = State::read(dir, &catalog, false);
        state.version = 1 << 54;
        for value in [
            json!({"type":"SetTheme","id":"4"}),
            json!({"type":"SetWidth","mode":"wide"}),
            json!({"type":"SetFont","theme":"4","slot":"code","font":"googleCode"}),
            json!({"type":"SetFont","theme":"4","slot":"body","font":"inter"}),
            json!({"type":"SetTheme","id":"native"}),
        ] {
            assert!(
                state
                    .change(dir, &catalog, serde_json::from_value(value).unwrap())
                    .unwrap()
            );
        }
        assert_eq!(state.message()["version"], "18014398509481989");
        let saved = selection(dir, &catalog);
        assert_eq!(saved, state.selected);
        assert_eq!(saved.last, "4");
        assert_eq!(saved.fonts["4"].code, "googleCode");
        assert_eq!(saved.fonts["4"].body, "inter");
        assert_eq!(saved.conversation_width.mode, WidthMode::Wide);
        assert!(
            !state
                .change(
                    dir,
                    &catalog,
                    Operation::SetTheme {
                        id: "native".into()
                    }
                )
                .unwrap()
        );
        assert!(
            state
                .change(
                    dir,
                    &catalog,
                    Operation::SetTheme {
                        id: "missing".into()
                    }
                )
                .is_err()
        );
        assert!(
            state
                .change(
                    &dir.join("choice"),
                    &catalog,
                    Operation::ResetFonts { theme: "4".into() }
                )
                .is_err()
        );
        assert_eq!(state.selected, saved);
        assert_eq!(state.version, (1 << 54) + 5);
        assert!(
            state
                .change(dir, &catalog, Operation::ResetFonts { theme: "4".into() })
                .unwrap()
        );
        assert!(state.selected.fonts.is_empty());
        for invalid in [
            json!({"type":"SetTheme","id":"4","path":"x"}),
            json!({"type":"SetWidth","mode":"custom"}),
            json!({"type":"Maintenance","op":{"maintenance":"update","version":"1","url":"bad"}}),
            json!({"type":"Library","op":{"action":"inspect","data":"","path":"x"}}),
        ] {
            assert!(serde_json::from_value::<Operation>(invalid).is_err());
        }
    }
}
