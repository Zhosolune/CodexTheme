//! 主题交换格式。只在内存读取固定数据项，不解压用户提供的路径或执行模块。
use crate::{Result, theme::Rules};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const MAX_BYTES: usize = 512 * 1024;
const FILES: [&str; 5] = [
    "manifest.json",
    "theme.json",
    "typography.json",
    "preview.png",
    "LICENSE.txt",
];
const BAD: &str = "主题包损坏、内容过大或文件列表无效。";

// 可分享主题只接受视觉属性，禁止任意覆盖页面结构或加载外部资源。
fn portable_css(css: &str) -> Result<()> {
    let allowed = [
        "color",
        "background",
        "background-color",
        "border",
        "border-color",
        "border-width",
        "border-style",
        "border-radius",
        "box-shadow",
        "text-shadow",
        "font-weight",
        "font-size",
        "font-family",
        "font-style",
        "line-height",
        "letter-spacing",
        "text-decoration",
        "text-decoration-color",
        "text-underline-offset",
        "padding",
        "padding-inline",
        "padding-block",
        "margin",
        "fill",
        "stroke",
        "outline",
        "outline-color",
        "outline-offset",
        "opacity",
    ];
    let err =
        "可分享主题只支持简单的本地配色、字体和边框 CSS。请移除布局、外部资源、注释或嵌套规则。";
    if css.contains("/*") || css.contains(['\\', '@', '<']) {
        return Err(err.into());
    }
    for block in css.split('}').map(str::trim).filter(|b| !b.is_empty()) {
        let (selector, body) = block.split_once('{').ok_or(err)?;
        if selector.trim().is_empty() || body.contains('{') || selector.contains(';') {
            return Err(err.into());
        }
        for pair in body.split(';').map(str::trim).filter(|v| !v.is_empty()) {
            let (key, value) = pair.split_once(':').ok_or(err)?;
            let value = value.trim().to_ascii_lowercase();
            if !allowed.contains(&key.trim().to_ascii_lowercase().as_str())
                || value.is_empty()
                || value.contains(':')
                || value.contains("attr(")
                || value.contains("image(")
                || value.contains("url(")
            {
                return Err(err.into());
            }
        }
    }
    Ok(())
}

// 两种入口均以同一标准重新验证主题、字体和元数据，不接受未知的格式版本。
fn decode(rules: &Rules, parts: &BTreeMap<String, Vec<u8>>) -> Result<Value> {
    let read = |name: &str| -> Result<Value> {
        serde_json::from_slice(parts.get(name).ok_or(BAD)?).map_err(|_| BAD.into())
    };
    let mut manifest = read(FILES[0])?;
    if manifest["schemaVersion"] != 1 || manifest["format"] != "codex-theme" {
        return Err("不支持的主题包版本。".into());
    }
    let name = rules.name(&manifest["name"])?;
    let mut raw = read(FILES[1])?;
    if !raw.is_object() || !manifest["id"].is_string() || !manifest["version"].is_string() {
        return Err(BAD.into());
    }
    if raw.as_object().unwrap().keys().any(|s| {
        !matches!(
            s.as_str(),
            "partial" | "colors" | "appearance" | "layout" | "finish" | "css"
        )
    }) {
        return Err(BAD.into());
    }
    raw["meta"] = manifest.take();
    raw["typography"] = read(FILES[2])?;
    let mut data = rules.validate(&raw, false)?;
    if data["finish"] != raw["finish"] {
        return Err("此装饰预设需要更新的 Codex Theme。".into());
    }
    portable_css(data["css"].as_str().ok_or(BAD)?)?;
    data["name"] = json!(name);
    Ok(data)
}

/// 解析外部 .cdtheme。限制实际解压长度、文件数量及各项名称，拒绝链接和重复项。
pub fn unpack(rules: &Rules, bytes: &[u8]) -> Result<Value> {
    if bytes.len() > MAX_BYTES {
        return Err(BAD.into());
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD)?;
    if !(3..=FILES.len()).contains(&zip.len())
        || zip
            .decompressed_size()
            .is_none_or(|n| n > MAX_BYTES as u128)
    {
        return Err(BAD.into());
    }
    let mut parts = BTreeMap::new();
    let mut left = MAX_BYTES;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|_| BAD)?;
        let name = f.name().to_string();
        if !FILES.contains(&name.as_str())
            || !f.is_file()
            || f.is_symlink()
            || f.encrypted()
            || parts.contains_key(&name)
        {
            return Err(BAD.into());
        }
        let mut data = vec![];
        f.take((left + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|_| BAD)?;
        left = left.checked_sub(data.len()).ok_or(BAD)?;
        parts.insert(name, data);
    }
    decode(rules, &parts)
}

// 用已校验的实际颜色绘制缩略图，导出内容不含客户端画面。
fn preview(theme: &Value) -> Result<Vec<u8>> {
    let rgb = |key: &str, fallback: &str| {
        let hex = theme["colors"][key].as_str().unwrap_or(fallback);
        let b = u32::from_str_radix(&hex[1..], 16).unwrap().to_be_bytes();
        [b[1], b[2], b[3]]
    };
    let palette = [
        rgb("side", "#eceff4"),
        rgb("chat", "#fafbfd"),
        rgb("bubble", "#e1edff"),
        rgb("input", "#ffffff"),
        rgb("accent", "#2563bb"),
        rgb("text", "#243044"),
        rgb("selected", "#d4dff1"),
    ];
    let mut pixels = Vec::new();
    for y in 0..180 {
        for x in 0..320 {
            let i = match (x, y) {
                (6..=65, 44..=59) => 6,
                (0..=72, _) => 0,
                (194..=284, 32..=55) => 2,
                (106..=230, 74..=77) | (106..=265, 86..=89) | (106..=195, 98..=101) => 5,
                (260..=275, 142..=157) => 4,
                (104..=284, 130..=165) => 3,
                _ => 1,
            };
            pixels.extend_from_slice(&palette[i]);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 320, 180);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&pixels))
        .map_err(|_| "生成预览失败")?;
    Ok(out)
}

/// 导出标准主题包或可解压至 themes/builtin 的开发包。
pub fn pack(rules: &Rules, input: &Value, source: bool) -> Result<Vec<u8>> {
    let mut theme = rules.validate(input, false)?;
    let obj = theme.as_object_mut().ok_or(BAD)?;
    let mut meta = obj.remove("meta").ok_or("请先填写主题信息。")?;
    let fonts = obj.remove("typography").ok_or("请先选择字体。")?;
    meta["format"] = json!("codex-theme");
    meta["schemaVersion"] = json!(1);
    meta["name"] = json!(rules.name(&input["name"])?);
    let mut parts = BTreeMap::new();
    for (key, value) in FILES.iter().zip([&meta, &theme, &fonts]) {
        parts.insert(
            key.to_string(),
            serde_json::to_vec_pretty(value).map_err(|_| BAD)?,
        );
    }
    decode(rules, &parts)?;
    parts.insert("preview.png".into(), preview(&theme)?);
    parts.insert(
        "LICENSE.txt".into(),
        meta["license"]
            .as_str()
            .unwrap_or_default()
            .as_bytes()
            .to_owned(),
    );
    let prefix = if source {
        parts.insert("theme.mjs".into(),b"import manifest from './manifest.json' with {type:'json'};\nimport theme from './theme.json' with {type:'json'};\nimport typography from './typography.json' with {type:'json'};\nexport default {manifest,theme,typography};\n".to_vec());
        parts.insert("README.md".into(),"将本目录放到 themes/builtin 后重新构建。以三个 JSON 为准，theme.mjs 仅用于外部开发工具，不会在构建时执行。\n".as_bytes().to_vec());
        format!("{}/", meta["id"].as_str().ok_or(BAD)?)
    } else {
        String::new()
    };
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        w.start_file(format!("{prefix}{name}"), SimpleFileOptions::default())
            .map_err(|_| BAD)?;
        w.write_all(&data).map_err(|_| BAD)?;
    }
    let bytes = w.finish().map_err(|_| BAD)?.into_inner();
    if !source {
        unpack(rules, &bytes)?;
    }
    Ok(bytes)
}

/// 构建时只读取子目录的三个数据文件，按稳定标识排序并拒绝冲突。
pub fn developers(dir: &Path, rules: &Rules) -> Result<Vec<Value>> {
    let mut out = vec![];
    let mut ids = HashSet::new();
    for ent in fs::read_dir(dir).map_err(|_| "找不到内置主题目录")? {
        let ent = ent.map_err(|_| BAD)?;
        if !ent.file_type().map_err(|_| BAD)?.is_dir() {
            continue;
        }
        let mut parts = BTreeMap::new();
        for name in &FILES[..3] {
            let path = ent.path().join(name);
            let attr = fs::symlink_metadata(&path)
                .map_err(|_| format!("主题目录缺少 {}", path.display()))?;
            if !attr.is_file() || attr.len() > MAX_BYTES as u64 {
                return Err(BAD.into());
            }
            parts.insert(name.to_string(), fs::read(path).map_err(|_| BAD)?);
        }
        let mut data = decode(rules, &parts)?;
        let id = format!("builtin-{}", data["meta"]["id"].as_str().ok_or(BAD)?);
        if !ids.insert(id.clone()) {
            return Err("内置主题标识重复。".into());
        }
        data["id"] = json!(id);
        data["family"] = json!("扩展预设");
        out.push(data);
    }
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    fn sample() -> Value {
        json!({"name":"石青","meta":{"id":"stone","version":"1.0.0","description":"简洁","author":"测试","license":"MIT"},
          "partial":true,"colors":{"chat":"#fafbf9","accent":"#386b4b"},"css":".sidebar-item {border-radius: 16px !important;}",
          "typography":{"ui":"google","body":"inter","code":"slab"},
          "layout":{"lineHeight":1.72,"markers":"depth","codeGap":0,"quoteWidth":4},
          "appearance":{"chat":{"radius":21,"opacity":80},
          "table":{"tableHeader":"#e9ede9","borderColor":"#d6ddd6","paddingX":12,"weight":"600"}}})
    }
    #[test]
    fn imported_meadow_keeps_typography_profile() {
        let rules = Rules::new().unwrap();
        let mut theme = sample();
        theme["finish"] = json!("meadow");
        let bytes = pack(&rules, &theme, false).unwrap();
        let item = rules.entry(&unpack(&rules, &bytes).unwrap()).unwrap();
        assert_eq!(item["finish"], "meadow");
        assert_eq!(item["typography"], theme["typography"]);
    }
    #[test]
    fn both_formats_render_identically() {
        let rules = Rules::new().unwrap();
        let value = sample();
        let bytes = pack(&rules, &value, false).unwrap();
        let edited = unpack(&rules, &bytes).unwrap();
        assert_eq!(edited, value);
        let source = pack(&rules, &value, true).unwrap();
        assert!(unpack(&rules, &source).is_err());
        let dir = tempdir().unwrap();
        let mut zip = ZipArchive::new(Cursor::new(source)).unwrap();
        assert!(zip.by_name("stone/preview.png").unwrap().size() > 100);
        zip.extract(dir.path()).unwrap();
        fs::write(dir.path().join("stone/theme.mjs"), "throw Error()").unwrap();
        let mut compiled = developers(dir.path(), &rules).unwrap();
        assert_eq!(compiled.len(), 1);
        let item = compiled.pop().unwrap();
        assert_eq!(item["id"], "builtin-stone");
        assert_eq!(rules.entry(&item).unwrap(), rules.entry(&edited).unwrap());
        let css = rules.css(&edited).unwrap();
        assert!(css.contains("line-height:1.72") && css.contains("list-style-type:disc"));
        let mut legacy = sample();
        legacy.as_object_mut().unwrap().remove("layout");
        let old = pack(&rules, &legacy, false).unwrap();
        assert_eq!(unpack(&rules, &old).unwrap(), legacy);
    }

    #[test]
    fn refuse_unsafe_data_and_nonstandard_archives() {
        let rules = Rules::new().unwrap();
        for (field, invalid) in [
            ("/meta/id", "../bad"),
            ("/meta/version", "beta"),
            ("/typography/body", "remote"),
            ("/layout/markers", "unknown"),
            ("/layout/lineHeight", "1.5em"),
            ("/css", "p{position:fixed}"),
            ("/css", "p{background:url(https://example.invalid)}"),
        ] {
            let mut data = sample();
            *data.pointer_mut(field).unwrap() = json!(invalid);
            assert!(pack(&rules, &data, false).is_err(), "{field}");
        }
        assert!(unpack(&rules, &vec![0; MAX_BYTES + 1]).is_err());
        for name in ["../theme.json", "program.js", "assets/remote.dll"] {
            let mut zip = ZipWriter::new(Cursor::new(vec![]));
            for file in [FILES[0], FILES[1], FILES[2], name] {
                zip.start_file(file, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"{}").unwrap();
            }
            assert!(unpack(&rules, &zip.finish().unwrap().into_inner()).is_err());
        }
    }
}
