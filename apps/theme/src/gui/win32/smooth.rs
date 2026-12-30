//! 在原生窗口和自绘按钮的 DC 上使用同一套 Direct2D / DirectWrite 绘制。
use super::Layout;
use std::cell::RefCell;
use windows_api::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
    core::{Result, w},
};

pub(super) struct Renderer {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    fonts: IDWriteFactory,
}

thread_local! {
    static RENDERER: RefCell<Option<Renderer>> = const { RefCell::new(None) };
}

fn bounds(r: super::RECT) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}

impl Renderer {
    /// 在 UI 线程仍正常运行时释放绘图资源，避免在进程卸载 DLL 时析构 DirectWrite。
    pub(super) fn release() {
        RENDERER.with_borrow_mut(|slot| *slot = None);
    }

    fn new() -> Result<Self> {
        // SAFETY: 工厂及其资源仅在创建它们的 UI 线程上使用。坐标已按窗口 DPI 换算为像素。
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let fonts: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let defaults = fonts.CreateRenderingParams()?;
            let params = fonts.CreateCustomRenderingParams(
                defaults.GetGamma(),
                defaults.GetEnhancedContrast(),
                0.0,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            )?;
            target.SetTextRenderingParams(&params);
            Ok(Self {
                target,
                brush,
                fonts,
            })
        }
    }

    pub(super) fn draw(
        dc: super::HDC,
        width: i32,
        height: i32,
        paint: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<()> {
        RENDERER.with_borrow_mut(|slot| {
            if slot.is_none() {
                *slot = Some(Self::new()?);
            }
            let renderer = slot.as_ref().unwrap();
            let target = &renderer.target;
            let rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            // SAFETY: DC 在本次绘制期间有效。即使文字排版失败也要结束绘制，再由 GDI 重画。
            let result = unsafe {
                target.BindDC(HDC(dc), &rect).and_then(|()| {
                    target.BeginDraw();
                    let painted = paint(renderer);
                    target.EndDraw(None, None).and(painted)
                })
            };
            if result.is_err() {
                *slot = None;
            }
            result
        })
    }

    fn color(&self, rgb: u32) -> &ID2D1SolidColorBrush {
        let [_, r, g, b] = rgb.to_be_bytes();
        // SAFETY: 画刷只供当前绘制目标按顺序使用。
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            });
        }
        &self.brush
    }

    pub(super) fn fill(&self, r: super::RECT, rgb: u32, radius: f32) {
        let rect = bounds(r);
        let brush = self.color(rgb);
        // SAFETY: 矩形和画刷在调用期间有效。圆点、胶囊的半径不能超过短边的一半。
        unsafe {
            if radius == 0.0 {
                self.target.FillRectangle(&rect, brush);
            } else {
                let radius = radius.min((r.right - r.left).min(r.bottom - r.top) as f32 / 2.0);
                self.target.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: radius,
                        radiusY: radius,
                    },
                    brush,
                );
            }
        }
    }

    pub(super) fn label(
        &self,
        r: super::RECT,
        text: &str,
        size: f32,
        rgb: u32,
        layout: Layout,
    ) -> Result<()> {
        let family = if matches!(layout, Layout::Icon) {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Microsoft YaHei UI")
        };
        let weight = if matches!(layout, Layout::Title) {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        // SAFETY: 字符串、格式和画刷在绘制调用期间有效，DirectWrite 按 UTF-16 长度读取。
        unsafe {
            let format = self.fonts.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            if !matches!(layout, Layout::Block) {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            if matches!(layout, Layout::Center | Layout::Icon) {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            } else if matches!(layout, Layout::Right) {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            }
            if !matches!(layout, Layout::Icon) {
                let ellipsis = self.fonts.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &ellipsis,
                )?;
            }
            self.target.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                &format,
                &bounds(r),
                self.color(rgb),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
}
