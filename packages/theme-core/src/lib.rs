use std::{fs, path::Path};
pub mod package;
pub mod storage;
pub mod theme;

pub type Result<T> = std::result::Result<T, String>;
pub const TYPOGRAPHY: &str = include_str!("../typography.mjs");
/// 保留旧版完整编码接口，数据仅取自已验证的随包字体。
pub fn font_data(root: &Path, id: &str) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    Some(STANDARD.encode(font_bytes(root, id)?))
}

/// 诊断只核实随包字体完整性，避免为检查构造整份编码字符串。
pub fn check_font(root: &Path, id: &str) -> bool {
    font_bytes(root, id).is_some()
}

/// 返回同一份已校验字节。路径、文件类型、长度和摘要由程序固定。
pub fn font_bytes(root: &Path, id: &str) -> Option<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let (name, len, hash) = match id {
        "googleCode" => (
            "GoogleSansCode.ttf",
            126224,
            "c9649573afcd966f61096b1e9c3c3115e7b54315ca2adf9839c6f8b17d5f8e1f",
        ),
        "google" => (
            "GoogleSansFlex.ttf",
            3910784,
            "a9ac770798857d5e8ac593ced42b22e40a7c08cec98319f92b0eccc2783a77ba",
        ),
        "inter" => (
            "Inter.ttf",
            876576,
            "29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031",
        ),
        "slab" => (
            "SarasaMonoSlabSC-Regular.ttf",
            25733364,
            "ba4601e8662affbd1c5f891a6383eac66c64e5d284219223cc9a8c1644644d18",
        ),
        "sarasa" => (
            "SarasaUiSC-Regular.ttf",
            24049996,
            "a50953ae631ba84ca5902b1c46463ce83068a37ea721131c025136e59174b68f",
        ),
        _ => return None,
    };
    let path = root.join("assets/fonts").join(name);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() != len {
        return None;
    }
    let data = fs::read(path).ok()?;
    use std::fmt::Write;
    let mut actual = String::with_capacity(64);
    for byte in Sha256::digest(&data) {
        write!(actual, "{byte:02x}").ok()?;
    }
    if actual != hash {
        return None;
    }
    Some(data)
}
