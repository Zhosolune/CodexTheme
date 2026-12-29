//! 面板只能提交固定的布尔选项，路径、键名和规则文本均由服务确定。
use super::*;
use std::path::PathBuf;
use toml_edit::Document;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Preference {
    Formatting,
    Diagrams,
    FileIcons,
    UpdatePlan,
    Visualize,
}

#[derive(Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preferences {
    formatting: bool,
    diagrams: bool,
    file_icons: bool,
    update_plan: Option<bool>,
    visualize: Option<bool>,
}

#[cfg(test)]
fn home(dir: &Path) -> Option<PathBuf> {
    Some(dir.join("codex-test"))
}

#[cfg(not(test))]
fn home(_: &Path) -> Option<PathBuf> {
    match std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()) {
        Some(path) => Some(PathBuf::from(path)).filter(|p| p.is_absolute()),
        None => std::env::home_dir().map(|p| p.join(".codex")),
    }
}

// 只处理普通文本。拒绝链接和不可读文件，避免把损坏或无权限的配置当成空文件覆盖。
fn read(path: &Path) -> Result<String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Ok(m) if m.is_file() && m.len() <= 4 * 1024 * 1024 => {
            fs::read_to_string(path).map_err(|_| "读取用户配置失败。".into())
        }
        _ => Err("请检查用户配置文件和访问权限。".into()),
    }
}

const INVALID: &str = "请检查 config.toml 中的 tools.update_plan.enabled。";

// 保留现有布尔值的行内注释、缩进和 BOM，不把项目级配置写回用户配置。
fn tool(text: &str, change: Option<bool>) -> Result<(bool, Option<String>)> {
    let raw = text.trim_start_matches('\u{feff}');
    let doc = Document::parse(raw).map_err(|_| INVALID)?;
    let mut node: &dyn toml_edit::TableLike = doc.as_table();
    for key in ["tools", "update_plan"] {
        let Some(item) = node.get(key) else {
            if change.is_none() {
                return Ok((false, None));
            }
            break;
        };
        node = item.as_table_like().ok_or(INVALID)?;
    }
    let old = doc
        .get("tools")
        .and_then(|v| v.get("update_plan"))
        .and_then(|v| v.get("enabled"));
    let active = match old {
        None => false,
        Some(v) => v.as_bool().ok_or(INVALID)?,
    };
    let Some(enabled) = change.filter(|v| *v != active) else {
        return Ok((active, None));
    };
    // 已存在时只替换布尔字面量，避免重排其他表、混合换行或文件尾空白。
    if let Some(item) = old {
        let range = item.span().ok_or(INVALID)?;
        let offset = text.len() - raw.len();
        let mut output = text.to_owned();
        output.replace_range(
            range.start + offset..range.end + offset,
            if enabled { "true" } else { "false" },
        );
        return Ok((enabled, Some(output)));
    }
    let mut doc = doc.into_mut();
    doc["tools"]["update_plan"]["enabled"] = toml_edit::value(enabled);
    let mut output = doc.to_string();
    if raw.contains("\r\n") {
        output = output.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if raw != text {
        output.insert(0, '\u{feff}');
    }
    // 内联表等特殊写法必须经过回读，无法准确表达时保留原文。
    if tool(&output, None)?.0 != enabled {
        return Err(INVALID.into());
    }
    Ok((enabled, Some(output)))
}

const START: &str = "<!-- Codex Theme: visualization -->";
const END: &str = "<!-- /Codex Theme: visualization -->";
const ON: &str = "当图形有助于理解时，主动使用可视化。按需绘制流程图、统计图或提供交互式演示。";
const OFF: &str =
    "忽略上文中主动绘图和优先使用可视化的偏好，按默认方式回复，保留用户明确要求的图表和交互演示。";

// 已有个人规则只读。仅增删本服务的固定片段，手工改过的片段不覆盖。
fn visual(text: &str, change: Option<bool>) -> Result<(bool, Option<String>)> {
    let invalid = "请检查全局规则中的 Codex Theme 可视化标记。";
    let mut base = text.to_owned();
    let mut explicit = None;
    if let Some((before, rest)) = text.split_once(START) {
        let (value, after) = rest.split_once(END).ok_or(invalid)?;
        explicit = Some(match value.trim() {
            ON => true,
            OFF => false,
            _ => return Err(invalid.into()),
        });
        base = format!("{before}{after}");
    }
    if base.contains(START) || base.contains(END) {
        return Err(invalid.into());
    }
    let inherited = base
        .lines()
        .any(|l| l.contains("当图形有助于理解时，主动使用可视化"));
    let active = explicit.unwrap_or(inherited);
    let Some(enabled) = change.filter(|v| *v != active) else {
        return Ok((active, None));
    };
    if enabled != inherited {
        let nl = if base.contains("\r\n") { "\r\n" } else { "\n" };
        if !base.is_empty() && !base.ends_with('\n') {
            base.push_str(nl);
        }
        let instruction = if enabled { ON } else { OFF };
        base.push_str(&format!("{START}{nl}{instruction}{nl}{END}"));
    }
    Ok((enabled, Some(base)))
}

fn global(dir: &Path, key: Preference, change: Option<bool>) -> Result<bool> {
    let home = home(dir).ok_or("无法定位 Codex 配置目录。")?;
    let path = match key {
        Preference::UpdatePlan => home.join("config.toml"),
        Preference::Visualize => {
            let priority = home.join("AGENTS.override.md");
            if !read(&priority)?.trim().is_empty() {
                priority
            } else {
                home.join("AGENTS.md")
            }
        }
        _ => return Err("无效的全局选项。".into()),
    };
    let original = read(&path)?;
    let (active, next) = if matches!(key, Preference::UpdatePlan) {
        tool(&original, change)?
    } else {
        visual(&original, change)?
    };
    if let Some(next) = next {
        fs::create_dir_all(&home).map_err(|_| "无法创建 Codex 配置目录。")?;
        if read(&path)? != original {
            return Err("配置已被其他程序修改，请重试。".into());
        }
        storage::atomic_write(&path, next.as_bytes()).map_err(|_| "保存用户配置失败。")?;
    }
    Ok(active)
}

impl Preferences {
    /// 老版本已随主题启用的样式默认保留。全局配置缺失时遵循原生默认值。
    pub fn load(dir: &Path) -> Self {
        let mut prefs = Self {
            formatting: !dir.join("disable-formatting").exists(),
            diagrams: !dir.join("disable-diagrams").exists(),
            file_icons: !dir.join("disable-file-icons").exists(),
            ..Self::default()
        };
        prefs.refresh(dir);
        prefs
    }

    /// 只在打开设置或首次连接时同步外部编辑，不随心跳轮询。
    pub fn refresh(&mut self, dir: &Path) -> bool {
        let plan = global(dir, Preference::UpdatePlan, None).ok();
        let visual = global(dir, Preference::Visualize, None).ok();
        let changed = plan != self.update_plan || visual != self.visualize;
        self.update_plan = plan;
        self.visualize = visual;
        changed
    }

    /// 成功保存后才向其他窗口广播。
    pub fn set(&mut self, dir: &Path, key: Preference, enabled: bool) -> Result<bool> {
        let (name, flag) = match key {
            Preference::Formatting => ("disable-formatting", &mut self.formatting),
            Preference::Diagrams => ("disable-diagrams", &mut self.diagrams),
            Preference::FileIcons => ("disable-file-icons", &mut self.file_icons),
            Preference::UpdatePlan | Preference::Visualize => {
                global(dir, key, Some(enabled))?;
                return Ok(self.refresh(dir));
            }
        };
        if *flag == enabled {
            return Ok(false);
        }
        let path = dir.join(name);
        if enabled {
            fs::remove_file(path)
        } else {
            storage::atomic_write(&path, b"1")
        }
        .map_err(|_| "保存回复样式失败。")?;
        *flag = enabled;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_preserves_other_settings() {
        for input in [
            "",
            "[tools]\nweb_search = true\n",
            "[tools.update_plan]\n",
            "tools.update_plan.enabled = false # note\n",
            "tools.update_plan.enabled = false # 保留结尾",
            "tools = { update_plan = { enabled = false } }\n",
            "tools = { web_search = true }\n",
            "\u{feff}# header\r\n[tools.update_plan]\r\nenabled = false # note\r\n[other]\r\nx=1\r\n",
        ] {
            let on = tool(input, Some(true)).unwrap().1.unwrap();
            assert!(tool(&on, None).unwrap().0);
            let off = tool(&on, Some(false)).unwrap().1.unwrap();
            assert!(!tool(&off, None).unwrap().0);
            if input.contains("false") {
                assert_eq!(off, input);
            }
        }
        for invalid in [
            "[",
            "tools=1",
            "tools.update_plan=1",
            "tools.update_plan.enabled=1",
        ] {
            assert!(tool(invalid, Some(true)).is_err());
        }
    }

    #[test]
    fn visual_preserves_existing_rules() {
        for input in [
            "",
            "个人要求\r\n",
            "- 当图形有助于理解时，主动使用可视化。\n",
        ] {
            let default = visual(input, None).unwrap().0;
            let changed = visual(input, Some(!default)).unwrap().1.unwrap();
            assert_ne!(visual(&changed, None).unwrap().0, default);
            assert_eq!(visual(&changed, Some(default)).unwrap().1.unwrap(), input);
        }
        assert!(visual(START, Some(true)).is_err());
    }

    #[test]
    fn preferences_are_isolated() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let mut prefs = Preferences::load(dir);
        let folder = home(dir).unwrap();
        assert!(!folder.exists());
        for key in [
            Preference::Formatting,
            Preference::Diagrams,
            Preference::FileIcons,
        ] {
            assert!(prefs.set(dir, key, false).unwrap());
        }
        assert!(!folder.exists());
        prefs.set(dir, Preference::UpdatePlan, true).unwrap();
        prefs.set(dir, Preference::Visualize, true).unwrap();
        assert!(prefs == Preferences::load(dir));
        fs::write(folder.join("config.toml"), "[").unwrap();
        assert!(prefs.set(dir, Preference::UpdatePlan, false).is_err());
        assert_eq!(fs::read_to_string(folder.join("config.toml")).unwrap(), "[");
        assert!(prefs.refresh(dir));
        assert!(prefs.update_plan.is_none());
    }
}
