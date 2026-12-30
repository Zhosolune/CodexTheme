//! 文本选择、换行和键盘滚动仍由原生 EDIT 处理。父窗口只提供滑块及其放大的命中区域。
use super::*;
use windows_sys::Win32::UI::Controls::{
    EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_GETRECT, EM_LINESCROLL,
};

pub(super) struct Scroll {
    doc: HWND,
    track: Area,
    total: i32,
    visible: i32,
    drag: Option<i32>,
    wheel: i32,
}

#[test]
fn native_scroll_tracks_wrap_wheel_drag_and_page_keys() {
    let mut win = Window::create("滚动测试").unwrap();
    let mut m = Model {
        page: Page::Help,
        ..Default::default()
    };
    for dpi in [96, 120, 144, 192] {
        win.dpi = dpi;
        for topic in 0..6 {
            m.topic = topic;
            win.draw(&m).unwrap();
            let scroll = win.scroll.as_mut().unwrap();
            let mut input = MSG {
                hwnd: win.hwnd,
                ..Default::default()
            };
            let mut send = |scroll: &mut Scroll, msg, key, lp| {
                input.message = msg;
                input.wParam = key;
                input.lParam = lp;
                assert!(scroll.handle(win.hwnd, dpi, &input));
            };
            let initial = scroll.thumb().0;
            assert_eq!(scroll.first(), 0);
            send(scroll, WM_KEYDOWN, VK_NEXT as _, 0);
            assert!(scroll.first() > 0 && scroll.thumb().0.1 > initial.1);
            send(scroll, WM_KEYDOWN, VK_HOME as _, 0);
            assert_eq!(scroll.first(), 0);
            let pos = |y| ((px(y, dpi) << 16) | px(initial.0 + 3, dpi)) as isize;
            send(scroll, WM_LBUTTONDOWN, 0, pos(initial.1 + 5));
            send(scroll, WM_MOUSEMOVE, 0, pos(391));
            send(scroll, WM_LBUTTONUP, 0, pos(391));
            assert_eq!(
                scroll.first(),
                scroll.total - scroll.visible,
                "{dpi} {topic}"
            );
            assert_eq!(
                scroll.thumb().0.1 + initial.3,
                scroll.track.1 + scroll.track.3
            );
            send(scroll, WM_MOUSEWHEEL, 120 << 16, 0);
            assert!(scroll.first() < scroll.total - scroll.visible);
        }
    }
    m.page = Page::Diagnostics;
    m.report.text = "无需滚动".into();
    win.draw(&m).unwrap();
    assert!(win.scroll.is_none());
}

impl Scroll {
    pub fn new(doc: HWND, track: Area, face: HFONT) -> Option<Self> {
        // SAFETY: 在设置字体及边距后读取实际排版高度和折行数，随控件一起重建。
        unsafe {
            let mut bounds = RECT::default();
            SendMessageW(doc, EM_GETRECT, 0, &mut bounds as *mut RECT as _);
            let dc = GetDC(doc);
            let old = SelectObject(dc, face);
            let mut metrics = TEXTMETRICW::default();
            GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, old);
            ReleaseDC(doc, dc);
            let visible = ((bounds.bottom - bounds.top) / metrics.tmHeight.max(1)).max(1);
            let total = SendMessageW(doc, EM_GETLINECOUNT, 0, 0) as i32;
            (total > visible).then_some(Self {
                doc,
                track,
                total,
                visible,
                drag: None,
                wheel: 0,
            })
        }
    }

    fn first(&self) -> i32 {
        // SAFETY: doc 由当前窗口持有，销毁前先丢弃 Scroll。
        unsafe { SendMessageW(self.doc, EM_GETFIRSTVISIBLELINE, 0, 0) as i32 }
    }

    fn move_to(&self, line: i32) {
        let delta = line.clamp(0, self.total - self.visible) - self.first();
        // SAFETY: EM_LINESCROLL 使用有符号行数，不改变选区。
        unsafe {
            SendMessageW(self.doc, EM_LINESCROLL, 0, delta as isize);
        }
    }

    pub fn thumb(&self) -> (Area, bool) {
        let Area(x, y, _, h) = self.track;
        let height = (h * self.visible / self.total).max(28);
        let max = self.total - self.visible;
        let top = y + ((h - height) * self.first().min(max) + max / 2) / max;
        (Area(x + 5, top, 6, height), self.drag.is_some())
    }

    fn refresh(&self, parent: HWND, dpi: i32) {
        let thumb = Some(self.thumb());
        FRAME.with_borrow_mut(|(scene, _)| {
            if thumb != scene.thumb {
                scene.thumb = thumb;
                // SAFETY: 仅请求重绘文本框以外的滑轨。
                unsafe {
                    InvalidateRect(parent, &rect(self.track, dpi), 0);
                }
            }
        });
    }

    pub fn handle(&mut self, parent: HWND, dpi: i32, msg: &MSG) -> bool {
        // SAFETY: 只处理本线程窗口消息。拖动坐标来自父窗口客户区，捕获结束时终止拖动。
        unsafe {
            if self.drag.is_some() && GetCapture() != parent {
                self.drag = None;
            }
            match msg.message {
                WM_MOUSEWHEEL => {
                    let mut lines = 3u32;
                    SystemParametersInfoW(
                        SPI_GETWHEELSCROLLLINES,
                        0,
                        (&mut lines as *mut u32).cast(),
                        0,
                    );
                    self.wheel +=
                        (msg.wParam >> 16) as i16 as i32 * lines.min(self.visible as u32) as i32;
                    self.move_to(self.first() - self.wheel / 120);
                    self.wheel %= 120;
                }
                WM_KEYDOWN if msg.hwnd != self.doc => match msg.wParam as u16 {
                    VK_PRIOR => self.move_to(self.first() - self.visible),
                    VK_NEXT => self.move_to(self.first() + self.visible),
                    VK_HOME => self.move_to(0),
                    VK_END => self.move_to(self.total),
                    _ => return false,
                },
                WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP if msg.hwnd == parent => {
                    let x = msg.lParam as i16 as i32;
                    let y = (msg.lParam >> 16) as i16 as i32;
                    let track = rect(self.track, dpi);
                    let thumb = rect(self.thumb().0, dpi);
                    let height = thumb.bottom - thumb.top;
                    if msg.message == WM_LBUTTONDOWN && PtInRect(&track, POINT { x, y }) != 0 {
                        SetCapture(parent);
                        self.drag = Some(if (thumb.top..thumb.bottom).contains(&y) {
                            y - thumb.top
                        } else {
                            height / 2
                        });
                    }
                    let Some(offset) = self.drag else {
                        return false;
                    };
                    let span = (track.bottom - track.top - height).max(1);
                    let distance = (y - track.top - offset).clamp(0, span);
                    self.move_to((distance * (self.total - self.visible) + span / 2) / span);
                    if msg.message == WM_LBUTTONUP {
                        self.drag = None;
                        ReleaseCapture();
                    }
                }
                WM_TIMER if msg.hwnd == parent => {
                    // 同步原生键盘滚动和选区自动滚动。
                    self.refresh(parent, dpi);
                    return false;
                }
                _ => return false,
            }
            self.refresh(parent, dpi);
            true
        }
    }
}
