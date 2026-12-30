//! 发布策略集中在这里。仓库由发行方构建时固定，运行时不接受下载地址或脚本。
use crate::{
    Result, changes,
    deployment::{Bundle, CLI, FILES, LIMIT, MANAGER, Mode, unpack},
    https,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const ARCH: &str = if cfg!(target_arch = "aarch64") {
    "arm64"
} else {
    "x64"
};
// 发行方固定更新源，运行环境、客户端与主题包均不可改写。
pub const REPOSITORY: &str = "Zhosolune/CodexTheme";
const REQUIRE_IMMUTABLE: bool = true;
const OBSERVED: &[&str] = &["26.1218.6710.0"];
const BLOCKED: &[&str] = &[];
const INVALID: &str = "发行信息无效，仅支持正式版 v主版.次版.修订号。";
const UNTRUSTED: &str = "缺少唯一的本机更新包或可信的 SHA-256 摘要。";
const DAMAGED: &str = "更新包长度、版本或 SHA-256 校验失败。";

/// 比较正式版三段数字，拒绝前导零、预发布标签与溢出。
pub fn version(raw: &str) -> Option<[u32; 3]> {
    let mut parts = raw.split('.');
    let mut out = [0; 3];
    for value in &mut out {
        let part = parts.next()?;
        *value = part.parse().ok()?;
        if value.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}

fn classify(host: &str, blocked: &[&str]) -> &'static str {
    if blocked.contains(&host) {
        "blocked"
    } else if OBSERVED.contains(&host) {
        "observed"
    } else {
        "unknown"
    }
}

/// 已见过的宿主仅表示有适配样本，未知版本允许试用。
pub fn compatibility(host: &str) -> &'static str {
    classify(host, BLOCKED)
}

/// 安装、原版联动与连接前执行相同的保护。
pub fn compatible(host: &str) -> Result<()> {
    guard(host, BLOCKED)
}

fn guard(host: &str, blocked: &[&str]) -> Result<()> {
    if classify(host, blocked) == "blocked" {
        Err(format!(
            "客户端 {host} 明确不兼容，已暂停注入，请更新 Codex Theme。"
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn digest(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hash, "{byte:02x}").unwrap()
    }
    hash
}

#[derive(Deserialize)]
struct Github {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    immutable: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    id: u64,
    size: usize,
    state: String,
    digest: Option<String>,
}

/// 展示字段与内部下载凭据分离，页面没有指定资产或 URL 的能力。
#[derive(Serialize, Clone)]
pub struct Release {
    pub latest: String,
    pub notes: String,
    pub newer: bool,
    pub available: bool,
    pub reason: Option<String>,
    #[serde(skip)]
    assets: Vec<Asset>,
}

/// 管理窗口只缓存版本和校验标识。实际安装始终在持锁后重查固定发布源。
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Notice {
    pub version: String,
    pub identity: Option<String>,
    pub checked: u64,
}

fn now() -> u64 {
    std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
}

impl Notice {
    pub fn fresh(&self) -> bool {
        now()
            .checked_sub(self.checked)
            .is_some_and(|age| age < 86400)
    }

    pub fn read(dir: &Path) -> Option<Self> {
        let path = dir.join("latest-release.json");
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > 1024 {
            return None;
        }
        let info: Self = serde_json::from_slice(&changes::read(&path).ok()??).ok()?;
        version(&info.version)?;
        if let Some(id) = &info.identity {
            let digest = id.strip_prefix(&format!("{}@sha256:", info.version))?;
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
        }
        Some(info)
    }
}

impl Release {
    pub(crate) fn notice(&self) -> Notice {
        Notice {
            version: self.latest.clone(),
            identity: self.identity().ok(),
            checked: now(),
        }
    }

    /// 为同一安装的服务和桌面管理器共享检查结果。缓存失败不影响当前检查。
    pub fn remember(&self, dir: &Path) {
        use std::os::windows::fs::MetadataExt;
        if !dir.ends_with(".local/resident") || !dir.join("enabled").is_file() {
            return;
        }
        for path in dir.ancestors().take(2) {
            if !std::fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
            {
                return;
            }
        }
        if let Ok(data) = serde_json::to_vec(&self.notice()) {
            let _ = crate::storage::atomic_write(&dir.join("latest-release.json"), &data);
        }
    }
}

fn asset(assets: &[Asset], kind: &str) -> Result<Asset> {
    let name = format!("CodexTheme-{kind}-{ARCH}.zip");
    let mut matches = assets.iter().filter(|a| a.name == name);
    let item = matches.next().ok_or(UNTRUSTED)?;
    let hash = item
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or(UNTRUSTED)?;
    if matches.next().is_some()
        || item.id == 0
        || item.state != "uploaded"
        || !(1..=LIMIT).contains(&item.size)
        || hash.len() != 64
        || !hash.bytes().all(|v| v.is_ascii_hexdigit())
    {
        return Err(UNTRUSTED.into());
    }
    Ok(item.clone())
}

fn parse(bytes: &[u8], current: &str) -> Result<Release> {
    let info: Github = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if info.draft || info.prerelease {
        return Err(INVALID.into());
    }
    let latest = info.tag_name.strip_prefix('v').ok_or(INVALID)?;
    let newer = version(latest).ok_or(INVALID)? > version(current).ok_or(INVALID)?;
    let reason = if REQUIRE_IMMUTABLE && !info.immutable {
        Some("该 Release 未锁定，仅提供版本提示。".into())
    } else {
        asset(&info.assets, "Update").err()
    };
    Ok(Release {
        latest: latest.into(),
        notes: info.body.unwrap_or_default().chars().take(2048).collect(),
        newer,
        available: newer && reason.is_none(),
        reason,
        assets: info.assets,
    })
}

type Fetch<'a> = &'a dyn Fn(&str, usize, bool) -> Result<Vec<u8>>;
fn api(repo: &str) -> Result<String> {
    if repo.is_empty() {
        return Err("此构建未配置 GitHub 发布仓库，支持离线安装。".into());
    }
    if repo.split('/').count() != 2
        || !repo.split('/').all(|s| {
            !s.is_empty()
                && !matches!(s, "." | "..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err("发布仓库配置无效。".into());
    }
    Ok(format!("https://api.github.com/repos/{repo}/releases"))
}

/// 只请求编译时固定仓库的最新正式发行信息。
pub fn check(current: &str) -> Result<Release> {
    query(REPOSITORY, current, &https::get)
}

fn query(repo: &str, current: &str, get: Fetch<'_>) -> Result<Release> {
    let endpoint = api(repo)?;
    parse(
        &get(&format!("{endpoint}/latest"), 1024 * 1024, false)?,
        current,
    )
}

// 从固定仓库和数字 ID 重建下载路径，不使用远程提供的 browser_download_url。
fn download(endpoint: &str, asset: Asset, get: Fetch<'_>) -> Result<Vec<u8>> {
    let bytes = get(&format!("{endpoint}/assets/{}", asset.id), asset.size, true)?;
    if bytes.len() != asset.size || asset.digest != Some(format!("sha256:{}", digest(&bytes))) {
        return Err(DAMAGED.into());
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    arch: String,
    files: BTreeMap<String, String>,
}

impl Release {
    /// 为本次确认固定目标版本及内容，防止下载期间切换发行版。
    pub fn identity(&self) -> Result<String> {
        if !self.available {
            return Err(self
                .reason
                .clone()
                .unwrap_or_else(|| "没有可用的新版本。".into()));
        }
        Ok(format!(
            "{}@{}",
            self.latest,
            asset(&self.assets, "Update")?.digest.ok_or(UNTRUSTED)?
        ))
    }

    /// 轻量包中只放程序、说明和许可。字体仅在本地与目标清单不一致时下载。
    pub fn bundle(&self, root: &Path) -> Result<Bundle> {
        self.fetch(root, &api(REPOSITORY)?, &https::get)
    }

    fn fetch(&self, root: &Path, endpoint: &str, get: Fetch<'_>) -> Result<Bundle> {
        self.identity()?;
        let bytes = download(endpoint, asset(&self.assets, "Update")?, get)?;
        let mut files = unpack(
            &bytes,
            &[FILES[0], FILES[7], FILES[8], CLI, MANAGER, "manifest.json"],
        )?;
        let manifest: Manifest =
            serde_json::from_slice(&files.remove("manifest.json").ok_or(DAMAGED)?)
                .map_err(|_| DAMAGED)?;
        if manifest.arch != ARCH
            || manifest.version != self.latest
            || manifest.files.len() != FILES.len()
        {
            return Err(DAMAGED.into());
        }
        let matches = |name: &str, data: &[u8]| manifest.files.get(name) == Some(&digest(data));
        if !files.iter().all(|(name, data)| matches(name, data)) {
            return Err(DAMAGED.into());
        }
        let fonts = &FILES[1..7];
        for &name in fonts {
            if let Some(data) = changes::read(&root.join(name))?
                && matches(name, &data)
            {
                files.insert(name.into(), data);
            } else {
                let archive = download(endpoint, asset(&self.assets, "Fonts")?, get)?;
                let extra = unpack(&archive, fonts)?;
                if !extra.iter().all(|(name, data)| matches(name, data)) {
                    return Err(DAMAGED.into());
                }
                files.extend(extra);
                break;
            }
        }
        if files.values().map(Vec::len).sum::<usize>() > LIMIT {
            return Err(DAMAGED.into());
        }
        Bundle {
            version: Some(self.latest.clone()),
            files,
        }
        .select(Mode::read(root)?.unwrap_or(Mode::ServiceOnly))
    }
}

#[test]
fn stable_versions_and_host_policy() {
    assert!(version("1.10.0") > version("1.9.12"));
    for raw in [
        "01.0.0",
        "1.0",
        "1.0.0-beta",
        "-1.0.0",
        "1.0.0.0",
        "1.0.4294967296",
    ] {
        assert!(version(raw).is_none())
    }
    assert_eq!(compatibility("99.0.0.0"), "unknown");
    assert_eq!(compatibility(OBSERVED[0]), "observed");
    assert_eq!(classify(OBSERVED[0], OBSERVED), "blocked");
    assert!(guard(OBSERVED[0], OBSERVED).is_err());
    assert!(guard("99.0.0.0", OBSERVED).is_ok());
    assert!(api("").is_err());
    assert!(api("../evil").is_err());
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{
        cell::Cell,
        fs,
        io::{Cursor, Write},
    };

    fn item(kind: &str, id: u64, bytes: &[u8]) -> Value {
        json!({"name":format!("CodexTheme-{kind}-{ARCH}.zip"),"id":id,"state":"uploaded",
            "size":bytes.len(),"digest":format!("sha256:{}",digest(bytes)),"browser_download_url":"https://example.invalid/untrusted"})
    }
    fn info(version: &str, update: &[u8], fonts: &[u8]) -> Value {
        json!({"tag_name":format!("v{version}"),"body":"<p>说明</p>","draft":false,"prerelease":false,"immutable":true,
          "assets":[item("Update",1,update),item("Fonts",2,fonts)]})
    }

    #[test]
    fn cache_only_shares_release_metadata_and_rejects_invalid_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".local/resident");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("enabled"), b"1").unwrap();
        let release = parse(
            info("1.10.0", b"bundle", b"fonts").to_string().as_bytes(),
            "1.9.0",
        )
        .unwrap();
        release.remember(&dir);
        let mut cached = Notice::read(&dir).unwrap();
        assert!(cached.fresh());
        assert_eq!(cached.identity, Some(release.identity().unwrap()));
        let path = dir.join("latest-release.json");
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("http") && !raw.contains("说明"));
        cached.version = "2.0.0".into();
        fs::write(&path, serde_json::to_vec(&cached).unwrap()).unwrap();
        assert!(Notice::read(&dir).is_none());
        fs::write(&path, b"broken").unwrap();
        assert!(Notice::read(&dir).is_none());
    }

    #[test]
    fn check_metadata_and_reject_unsafe_releases() {
        let mut fixture = info("1.10.1", b"bundle", b"font");
        let data = fixture.to_string();
        let read = |url: &str, limit: usize, binary: bool| {
            assert_eq!(
                url,
                "https://api.github.com/repos/fixture/local/releases/latest"
            );
            assert_eq!(limit, 1024 * 1024);
            assert!(!binary);
            Ok(data.as_bytes().to_vec())
        };
        let next = query("fixture/local", "1.9.0", &read).unwrap();
        assert_eq!(next.notes, "<p>说明</p>");
        assert!(next.available);
        assert!(!query("fixture/local", "1.10.1", &read).unwrap().available);
        assert!(!query("fixture/local", "2.0.0", &read).unwrap().available);
        assert!(query("", "1.0.0", &|_, _, _| panic!("未配置时禁止联网")).is_err());
        assert!(query("fixture/local", "1.0.0", &|_, _, _| Err("离线".into())).is_err());
        let inspect = |value: &Value| parse(value.to_string().as_bytes(), "1.0.0");
        for key in ["draft", "prerelease"] {
            fixture[key] = json!(true);
            assert!(inspect(&fixture).is_err());
            fixture[key] = json!(false);
        }
        fixture["immutable"] = json!(false);
        assert!(!inspect(&fixture).unwrap().available);
        fixture["immutable"] = json!(true);
        let copy = fixture["assets"][0].clone();
        fixture["assets"][1] = copy;
        assert!(!inspect(&fixture).unwrap().available);
        fixture["assets"][1]["name"] = json!("other");
        fixture["assets"][0]["digest"] = Value::Null;
        assert!(!inspect(&fixture).unwrap().available);
    }

    fn archive(names: &[&str], manifest: Option<Value>) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default();
        for name in names {
            zip.start_file(*name, opt).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        if let Some(value) = manifest {
            zip.start_file("manifest.json", opt).unwrap();
            zip.write_all(value.to_string().as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    // 同一条生产下载、解包和校验路径，仅替换最外层网络传输。
    fn load(
        root: &Path,
        version: &str,
        update: &[u8],
        fonts: &[u8],
        count: usize,
    ) -> Result<Bundle> {
        let metadata = info(version, update, fonts);
        let release = parse(metadata.to_string().as_bytes(), "0.0.0")?;
        let calls = Cell::new(0);
        let result = release.fetch(root, "fixture", &|url, limit, binary| {
            calls.set(calls.get() + 1);
            let bytes = match url {
                "fixture/assets/1" => update,
                "fixture/assets/2" => fonts,
                _ => panic!("意外的请求地址"),
            };
            assert!(binary);
            assert_eq!(bytes.len(), limit);
            Ok(bytes.to_vec())
        });
        assert_eq!(calls.get(), count);
        result
    }

    #[test]
    fn reuse_fonts_recover_missing_and_reject_tampering() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let files: BTreeMap<_, _> = FILES.iter().map(|&n| (n, digest(n.as_bytes()))).collect();
        let mut manifest = json!({"arch":ARCH,"version":"1.0.0","files":files});
        let core = [FILES[0], FILES[7], FILES[8], CLI, MANAGER];
        let update = archive(&core, Some(manifest.clone()));
        let fonts = archive(&FILES[1..7], None);
        let lite = load(root, "1.0.0", &update, &fonts, 2).unwrap();
        assert!(lite.file(MANAGER).is_none() && lite.file(CLI).is_some());
        fs::create_dir_all(root.join(".local")).unwrap();
        fs::write(root.join(".local/installed"), b"full").unwrap();
        let bundle = load(root, "1.0.0", &update, &fonts, 2).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("assets/fonts")).unwrap();
        for name in FILES {
            fs::write(root.join(name), bundle.file(name).unwrap()).unwrap()
        }
        load(root, "1.0.0", &update, &fonts, 1).unwrap();
        fs::write(root.join(FILES[1]), b"bad").unwrap();
        load(root, "1.0.0", &update, &fonts, 2).unwrap();
        assert!(load(root, "1.0.0", &update, b"bad zip", 2).is_err());
        assert!(load(root, "1.0.1", &update, &fonts, 1).is_err());
        assert!(
            load(
                root,
                "1.0.0",
                &archive(&["../escape", FILES[7], FILES[8]], Some(manifest.clone())),
                &fonts,
                1
            )
            .is_err()
        );
        manifest["files"][FILES[0]] = json!("wrong");
        assert!(load(root, "1.0.0", &archive(&core, Some(manifest)), &fonts, 1).is_err());
        let metadata = info("1.0.0", &update, &fonts);
        let r = parse(metadata.to_string().as_bytes(), "0.1.0").unwrap();
        assert!(r.fetch(root, "fixture", &|_, n, _| Ok(vec![0; n])).is_err());
        assert_eq!(fs::read(root.join(FILES[1])).unwrap(), b"bad");
    }

    #[test]
    #[ignore = "需要先执行 scripts/package.ps1"]
    fn verify_delivery_online_archives() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dist = root.join("dist");
        let update = fs::read(dist.join(format!("CodexTheme-Update-{ARCH}.zip"))).unwrap();
        let fonts = fs::read(dist.join(format!("CodexTheme-Fonts-{ARCH}.zip"))).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let first = load(tmp.path(), CURRENT, &update, &fonts, 2).unwrap();
        let reused = load(&root, CURRENT, &update, &fonts, 1).unwrap();
        let target = if ARCH == "x64" { "x86_64" } else { "aarch64" };
        let exe = root.join(format!(
            "target/{target}-pc-windows-msvc/release/{}",
            FILES[0]
        ));
        assert!(first.file(FILES[0]).unwrap() == fs::read(exe).unwrap());
        for name in FILES {
            assert!(first.file(name) == reused.file(name))
        }
        tmp.close().unwrap();
    }
}
