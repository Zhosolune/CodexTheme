//! 生成各 DPI 对应的图标和 Windows 文件属性，版本来自工作区。
use std::{fs, path::Path};

// 三层交叠的色卡，按目标尺寸独立抗锯齿采样。
fn pixel(x: f32, y: f32) -> Option<[u8; 3]> {
    let u = (x - 0.5).abs();
    let v = (y - 0.5).abs();
    if (u - 0.25).max(0.).hypot((v - 0.25).max(0.)) > 0.23 {
        return None;
    }
    for (center, color) in [
        (0.34, [255, 255, 255]),
        (0.49, [166, 222, 255]),
        (0.64, [112, 240, 217]),
    ] {
        if (u - 0.22)
            .max(0.)
            .hypot(((y - center).abs() * 1.75 - 0.07).max(0.))
            < 0.06
        {
            return Some(color);
        }
    }
    Some([
        (93. - 52. * y) as u8,
        (78. + 36. * x) as u8,
        (232. - 42. * y) as u8,
    ])
}

fn icon() -> Vec<u8> {
    // 侧栏标志在 100%、125%、150%、175%、200% 下分别占 36、45、54、63、72 像素。
    let sizes = [16u32, 20, 24, 32, 36, 40, 45, 48, 54, 63, 64, 72, 128];
    let mut data = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let offset = images.len();
        for word in [40, n, n * 2, 0x00200001, 0, n * n * 4, 0, 0, 0, 0] {
            images.extend(word.to_le_bytes());
        }
        for row in (0..n).rev() {
            for col in 0..n {
                let mut rgb = [0u32; 3];
                let mut count = 0;
                for i in 0..16 {
                    let at = |p, d| (p as f32 + (d as f32 + 0.5) / 4.) / n as f32;
                    if let Some(c) = pixel(at(col, i % 4), at(row, i / 4)) {
                        count += 1;
                        for k in 0..3 {
                            rgb[k] += c[k] as u32;
                        }
                    }
                }
                for c in rgb.iter().rev() {
                    images.push((c / count.max(1)) as u8);
                }
                images.push(((count * 255 + 8) / 16) as u8);
            }
        }
        images.resize(images.len() + (n.div_ceil(32) * 4 * n) as usize, 0);
        data.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        data.extend(((images.len() - offset) as u32).to_le_bytes());
        data.extend(((6 + sizes.len() * 16 + offset) as u32).to_le_bytes());
    }
    data.extend(images);
    data
}

/// 安装器、管理器、控制台工具和后台服务共用一个带版本的资源文件。
pub fn compile(out: &Path) {
    println!("cargo:rerun-if-changed=resources.rs");
    let ico = out.join("theme.ico");
    fs::write(&ico, icon()).unwrap();
    let script = out.join("theme.rc");
    let version = env!("CARGO_PKG_VERSION");
    let words = version.replace('.', ",");
    fs::write(
        &script,
        format!(
            r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION {words},0
PRODUCTVERSION {words},0
FILEOS 0x40004L
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "Codex Theme\0"
      VALUE "FileDescription", "Codex Theme\0"
      VALUE "ProductVersion", "{version}\0"
      VALUE "FileVersion", "{version}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
            ico.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile_for_everything(&script, embed_resource::NONE)
        .manifest_required()
        .expect("无法编译 Windows 图标和版本信息");
}
