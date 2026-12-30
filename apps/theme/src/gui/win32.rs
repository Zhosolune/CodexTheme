//! 原生消息循环和双缓冲绘制。窗口过程只读取不可变场景，所有状态变更回到外层消息循环。
use super::{
    Event, Model, Page, Report, Result, Snapshot,
    view::{self, Area, Button, Layout, Scene},
};
use std::{
    cell::{Cell, RefCell},
    ptr,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{
                DRAWITEMSTRUCT, EM_SETMARGINS, EM_SETSEL, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
            },
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const CLASS: *const u16 = w!("CodexTheme.Desktop");
const WINDOW_STYLE: u32 =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const CLICK: u32 = WM_APP + 11;
const SCALE: u32 = WM_APP + 12;
const FIRST: usize = 101;
const DOC: usize = 80;
const FAILED: &str = "无法创建管理界面，请检查 Windows 桌面环境。";
thread_local! {
    static FRAME:RefCell<(Scene,i32)>=RefCell::new((Scene::default(),96));
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
}

// 焦点仍交还原按钮，只有键盘导航需要绘制外框。必须先于 IsDialogMessageW 更新。
fn input_mode(message: u32, key: WPARAM) -> bool {
    let keyboard = match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN => false,
        WM_KEYDOWN
            if matches!(
                key as u16,
                VK_TAB | VK_RETURN | VK_ESCAPE | VK_SPACE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN
            ) =>
        {
            true
        }
        _ => return false,
    };
    KEYBOARD.replace(keyboard) != keyboard
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// 窗口初始化失败时，仍可用基础系统对话框显示错误。
pub(super) fn error(text: &str) {
    // SAFETY: 调用期间字符串保持有效。
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(text).as_ptr(),
            w!("Codex Theme"),
            MB_ICONERROR,
        );
    }
}
fn color(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}
fn px(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}
fn rect(Area(x, y, w, h): Area, dpi: i32) -> RECT {
    RECT {
        left: px(x, dpi),
        top: px(y, dpi),
        right: px(x + w, dpi),
        bottom: px(y + h, dpi),
    }
}

fn font(size: i32, layout: Layout, dpi: i32) -> HFONT {
    // SAFETY: 负数为字符像素高度，系统字体回退由 Windows 负责。
    unsafe {
        CreateFontW(
            -px(size, dpi),
            0,
            0,
            0,
            if matches!(layout, Layout::Title) {
                600
            } else {
                400
            },
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            ANTIALIASED_QUALITY as _,
            0,
            if matches!(layout, Layout::Icon) {
                w!("Segoe MDL2 Assets")
            } else {
                w!("Microsoft YaHei UI")
            },
        )
    }
}

mod scroll;
mod smooth;

struct Painter {
    dc: HDC,
    dpi: i32,
}
impl Painter {
    fn draw(&self, area: Area, paint: impl Fn(&Canvas) -> windows_api::core::Result<()>) {
        let r = rect(area, self.dpi);
        let result =
            smooth::Renderer::draw(self.dc, r.right - r.left, r.bottom - r.top, |renderer| {
                paint(&Canvas {
                    painter: self,
                    area,
                    smooth: Some(renderer),
                })
            });
        if result.is_err() {
            // 绘制目标不可用时整帧回退，安装和修复入口仍可操作。
            let _ = paint(&Canvas {
                painter: self,
                area,
                smooth: None,
            });
        }
    }
    fn scene(&self, scene: &Scene) {
        self.draw(Area(0, 0, view::WIDTH, view::HEIGHT), |canvas| {
            canvas.scene(scene)
        });
        // 原生图标在 EndDraw 之后叠加，避免被缓冲区覆盖。
        for part in &scene.parts {
            if let view::Part::Logo(area) = part {
                let r = rect(*area, self.dpi);
                // SAFETY: 按实际像素大小读取图标资源，使用后释放本次加载的副本。
                unsafe {
                    let icon = LoadImageW(
                        GetModuleHandleW(ptr::null()),
                        1usize as _,
                        IMAGE_ICON,
                        r.right - r.left,
                        r.bottom - r.top,
                        LR_DEFAULTCOLOR,
                    );
                    DrawIconEx(
                        self.dc,
                        r.left,
                        r.top,
                        if icon.is_null() { app_icon() } else { icon },
                        r.right - r.left,
                        r.bottom - r.top,
                        0,
                        ptr::null_mut(),
                        DI_NORMAL,
                    );
                    if !icon.is_null() {
                        DestroyIcon(icon);
                    }
                }
            }
        }
    }
    fn button(&self, b: &Button, state: u32, hover: bool) {
        self.draw(b.rect, |canvas| canvas.button(b, state, hover));
    }
}

struct Canvas<'a> {
    painter: &'a Painter,
    area: Area,
    smooth: Option<&'a smooth::Renderer>,
}
impl Canvas<'_> {
    // 先对齐窗口中的绝对像素边界，再换算为控件坐标，避免分数缩放时差一个像素。
    fn rect(&self, Area(x, y, w, h): Area) -> RECT {
        let Area(left, top, _, _) = self.area;
        let dpi = self.painter.dpi;
        RECT {
            left: px(left + x, dpi) - px(left, dpi),
            top: px(top + y, dpi) - px(top, dpi),
            right: px(left + x + w, dpi) - px(left, dpi),
            bottom: px(top + y + h, dpi) - px(top, dpi),
        }
    }

    fn fill(&self, area: Area, rgb: u32, radius: i32) {
        let r = self.rect(area);
        if let Some(smooth) = self.smooth {
            return smooth.fill(r, rgb, (radius * self.painter.dpi) as f32 / 96.0);
        }
        let diameter = px(2 * radius, self.painter.dpi);
        // SAFETY: 使用系统提供的画笔与画刷，绘制后恢复原对象。
        unsafe {
            let old = SelectObject(self.painter.dc, GetStockObject(DC_BRUSH));
            let pen = SelectObject(self.painter.dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(self.painter.dc, color(rgb));
            if radius == 0 {
                Rectangle(self.painter.dc, r.left, r.top, r.right + 1, r.bottom + 1);
            } else {
                RoundRect(
                    self.painter.dc,
                    r.left,
                    r.top,
                    r.right + 1,
                    r.bottom + 1,
                    diameter,
                    diameter,
                );
            }
            SelectObject(self.painter.dc, pen);
            SelectObject(self.painter.dc, old);
        }
    }
    fn label(
        &self,
        area: Area,
        text: &str,
        size: i32,
        rgb: u32,
        layout: Layout,
    ) -> windows_api::core::Result<()> {
        let mut r = self.rect(area);
        if let Some(smooth) = self.smooth {
            return smooth.label(
                r,
                text,
                (size * self.painter.dpi) as f32 / 96.0,
                rgb,
                layout,
            );
        }
        let flags = DT_NOPREFIX
            | DT_END_ELLIPSIS
            | match layout {
                Layout::Center | Layout::Icon => DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                Layout::Title | Layout::Left => DT_SINGLELINE | DT_VCENTER,
                Layout::Right => DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                Layout::Block => DT_WORDBREAK,
            };
        let text = wide(text);

        // SAFETY: 字体在绘制结束、解除选中后立即释放。
        unsafe {
            let face = font(size, layout, self.painter.dpi);
            let previous = SelectObject(self.painter.dc, face);
            SetTextColor(self.painter.dc, color(rgb));
            SetBkMode(self.painter.dc, TRANSPARENT as i32);
            DrawTextW(self.painter.dc, text.as_ptr(), -1, &mut r, flags);
            SelectObject(self.painter.dc, previous);
            DeleteObject(face);
        }
        Ok(())
    }
    fn scene(&self, scene: &Scene) -> windows_api::core::Result<()> {
        use view::*;
        self.fill(Area(0, 0, WIDTH, HEIGHT), BACKGROUND, 0);
        for part in &scene.parts {
            match part {
                Part::Fill(area, bg, r) => self.fill(*area, *bg, *r),
                Part::Text(area, text, size, fg, layout) => {
                    self.label(*area, text, *size, *fg, *layout)?
                }
                Part::Logo(_) => {}
            }
        }
        if let Some((area, active)) = scene.thumb {
            self.fill(area, if active { MUTED } else { 0x8a8a8a }, 3);
        }
        Ok(())
    }
    fn button(&self, b: &Button, state: u32, hover: bool) -> windows_api::core::Result<()> {
        use view::*;
        let Area(_, _, width, height) = b.rect;
        let whole = Area(0, 0, width, height);
        let row = matches!(b.style, Style::Switch(_) | Style::Menu);
        let disabled = state & ODS_DISABLED != 0;
        let focus = !disabled && state & ODS_FOCUS != 0 && KEYBOARD.get();
        let pressed = !disabled && state & ODS_SELECTED != 0;
        let hover = !disabled && hover;
        let base = b.background;
        self.fill(whole, base, 0);
        let (bg, fg) = match b.style {
            _ if disabled => (base, MUTED),
            Style::Primary if pressed => (0x005499, PAPER),
            Style::Destructive if pressed => (0x79281f, PAPER),
            _ if pressed => (0xdddddd, INK),
            Style::Primary => (if hover { 0x005fb8 } else { ACCENT }, PAPER),
            Style::Destructive => (if hover { 0x8b2d22 } else { DANGER }, PAPER),
            Style::Quiet => {
                if hover {
                    (0xe9e9e9, INK)
                } else {
                    (base, MUTED)
                }
            }
            Style::Secondary => (PAPER, INK),
            Style::Current => (0xe6e6e6, INK),
            Style::Switch(_) | Style::Menu => (
                if hover { BACKGROUND } else { PAPER },
                if b.event == Event::Go(Page::Confirm(super::Action::Uninstall)) {
                    DANGER
                } else {
                    INK
                },
            ),
        };
        let inset = |pad| Area(pad, pad, width - 2 * pad, height - 2 * pad);
        if focus {
            self.fill(whole, ACCENT, 6);
            self.fill(inset(2), PAPER, 4);
            self.fill(inset(4), bg, 2);
        } else if b.style == Style::Secondary && !disabled {
            self.fill(whole, if hover { MUTED } else { OUTLINE }, 5);
            self.fill(inset(1), bg, 4);
        } else {
            self.fill(whole, bg, 5);
        }
        if b.style == Style::Current {
            self.fill(
                Area(if focus { 5 } else { 0 }, (height - 18) / 2, 3, 18),
                ACCENT,
                2,
            );
        }
        if row {
            let icon = if fg == DANGER { DANGER } else { MUTED };
            self.label(
                Area(8, 0, 28, height),
                &b.glyph.to_string(),
                18,
                icon,
                Layout::Icon,
            )?;
            self.label(
                Area(48, 0, width - 124, height),
                &b.caption,
                15,
                fg,
                Layout::Left,
            )?;
            if let Style::Switch(value) = b.style {
                let x = width - 52;
                let y = (height - 22) / 2;
                let track = if disabled {
                    OUTLINE
                } else if value {
                    ACCENT
                } else {
                    MUTED
                };
                self.fill(Area(x, y, 40, 22), track, 11);
                if value {
                    self.fill(Area(x + 21, y + 3, 16, 16), PAPER, 8);
                } else {
                    self.fill(Area(x + 1, y + 1, 38, 20), bg, 10);
                    self.fill(Area(x + 4, y + 4, 14, 14), track, 7);
                }
            } else {
                self.label(
                    Area(width - 36, 0, 24, height),
                    "\u{e76c}",
                    13,
                    MUTED,
                    Layout::Icon,
                )?;
            }
        } else if b.glyph != '\0' {
            let left = (width - b.caption.chars().count() as i32 * 14 - 26) / 2;
            self.label(
                Area(left, 0, 18, height),
                &b.glyph.to_string(),
                16,
                fg,
                Layout::Icon,
            )?;
            self.label(
                Area(left + 26, 0, width - left - 26, height),
                &b.caption,
                14,
                fg,
                Layout::Left,
            )?;
        } else {
            self.label(whole, &b.caption, 14, fg, Layout::Center)?;
        }
        Ok(())
    }
}

// 整页先在内存位图上绘制。背景刷新不覆盖原生按钮或滚动文本框。
fn paint(hwnd: HWND) {
    // SAFETY: 每次 BeginPaint 都对应 EndPaint，位图释放前恢复原对象。
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let target = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let dc = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, r.right, r.bottom);
        let old = SelectObject(dc, bitmap);
        FRAME.with_borrow(|(scene, dpi)| Painter { dc, dpi: *dpi }.scene(scene));
        BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}

fn app_icon() -> HICON {
    // SAFETY: 资源编号与构建脚本一致。
    unsafe { LoadIconW(GetModuleHandleW(ptr::null()), 1usize as _) }
}

#[cfg(test)]
mod tests;

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: 仅按对应窗口消息的约定读取系统在回调期间提供的结构指针。
    unsafe {
        match msg {
            WM_PAINT => paint(hwnd),
            WM_ERASEBKGND => return 1,
            WM_DRAWITEM if lp != 0 => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                FRAME.with_borrow(|(v, dpi)| {
                    if let Some(b) = v.buttons.get((item.CtlID as usize).wrapping_sub(FIRST)) {
                        let hover = under_pointer() == item.hwndItem;
                        Painter {
                            dc: item.hDC,
                            dpi: *dpi,
                        }
                        .button(b, item.itemState, hover);
                    }
                });
                return 1;
            }
            WM_COMMAND if wp >> 16 == BN_CLICKED as usize && lp != 0 => {
                PostMessageW(hwnd, CLICK, wp & 0xffff, lp);
            }
            WM_CTLCOLORSTATIC => {
                let dc = wp as HDC;
                SetTextColor(dc, color(view::INK));
                SetBkColor(dc, color(view::PAPER));
                SetDCBrushColor(dc, color(view::PAPER));
                return GetStockObject(DC_BRUSH) as _;
            }
            WM_DPICHANGED if lp != 0 => {
                let area = *(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    area.left,
                    area.top,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                PostMessageW(hwnd, SCALE, 0, 0);
            }
            WM_CLOSE => {
                PostMessageW(hwnd, CLICK, 0, 0);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    0
}

fn under_pointer() -> HWND {
    let mut point = POINT::default();
    // SAFETY: 仅读取系统指针下的窗口用于按钮悬停样式。
    unsafe {
        GetCursorPos(&mut point);
        WindowFromPoint(point)
    }
}

// 按当前显示器工作区限制窗口，低分辨率屏幕不会遮住底部主按钮。
fn resize(hwnd: HWND, center: bool) -> i32 {
    // SAFETY: 查询当前进程的窗口及其最近显示器，以物理像素设置窗口尺寸。
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = info.rcWork;
        let mut frame = RECT::default();
        AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, 0, dpi);
        let dw = frame.right - frame.left;
        let dh = frame.bottom - frame.top;
        let scale = (dpi as i32)
            .min((work.right - work.left - dw - 12) * 96 / view::WIDTH)
            .min((work.bottom - work.top - dh - 12) * 96 / view::HEIGHT)
            .max(64);
        let width = px(view::WIDTH, scale) + dw;
        let height = px(view::HEIGHT, scale) + dh;
        let mut old = RECT::default();
        GetWindowRect(hwnd, &mut old);
        let place = |from: i32, to: i32, size: i32, now: i32| {
            if center {
                (from + to - size) / 2
            } else {
                now.clamp(from, (to - size).max(from))
            }
        };
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            place(work.left, work.right, width, old.left),
            place(work.top, work.bottom, height, old.top),
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        scale
    }
}

struct Window {
    hwnd: HWND,
    dpi: i32,
    controls: Vec<HWND>,
    face: HFONT,
    hover: HWND,
    page: Page,
    pending_focus: Option<String>,
    scroll: Option<scroll::Scroll>,
}
impl Window {
    fn create(title: &str) -> Result<Self> {
        KEYBOARD.set(false);
        // SAFETY: 线程创建唯一窗口，并在同一线程销毁全部子控件。
        unsafe {
            let instance = GetModuleHandleW(ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: CLASS,
                hIcon: app_icon(),
                hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                0,
                CLASS,
                wide(title).as_ptr(),
                WINDOW_STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                view::WIDTH,
                view::HEIGHT,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            );
            if hwnd.is_null() {
                return Err(FAILED.into());
            }
            let dpi = resize(hwnd, true);
            Ok(Self {
                hwnd,
                dpi,
                controls: vec![],
                face: ptr::null_mut(),
                hover: ptr::null_mut(),
                page: Page::Home,
                pending_focus: None,
                scroll: None,
            })
        }
    }

    fn clear(&mut self) {
        self.scroll = None;
        // SAFETY: 所有句柄均只保存在当前窗口实例中，字体最后释放。
        unsafe {
            for child in self.controls.drain(..) {
                DestroyWindow(child);
            }
            if !self.face.is_null() {
                DeleteObject(self.face);
                self.face = ptr::null_mut();
            }
        }
    }

    fn control(&mut self, area: Area, id: usize, text: &str, edit: bool) -> Result<HWND> {
        let rect = rect(area, self.dpi);
        let style = if edit {
            (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32
        } else {
            BS_OWNERDRAW as u32
        };
        // SAFETY: 传入原生控件的初始标题由系统复制，父窗口负责其生命周期。
        let child = unsafe {
            CreateWindowExW(
                0,
                if edit { w!("EDIT") } else { w!("BUTTON") },
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                self.hwnd,
                id as HMENU,
                GetModuleHandleW(ptr::null()),
                ptr::null(),
            )
        };
        if child.is_null() {
            return Err(FAILED.into());
        }
        self.controls.push(child);
        Ok(child)
    }

    fn draw(&mut self, m: &Model) -> Result<()> {
        let mut scene = Scene::build(m);
        let locked = m.busy.is_some();
        // SAFETY: 重建控件时暂停重绘，避免页面切换过程中出现半绘制帧。
        unsafe {
            let active = GetFocus();
            let prior = self.controls.iter().position(|&hwnd| hwnd == active);
            // 跨页返回时按原操作恢复焦点。后台刷新可能增删按钮，不能复用旧索引。
            if locked && self.pending_focus.is_none() {
                self.pending_focus = FRAME.with_borrow(|(old, _)| {
                    prior
                        .and_then(|i| old.buttons.get(i))
                        .map(|b| b.caption.clone())
                });
            }
            let target = if matches!(m.page, Page::Confirm(_)) || m.error {
                // 确认页第一个控件是取消。不能将焦点直接移到执行按钮。
                (!scene.buttons.is_empty()).then_some(0)
            } else if self.page != m.page {
                scene
                    .buttons
                    .iter()
                    .position(|b| b.event == Event::Go(self.page))
                    .or_else(|| {
                        scene
                            .buttons
                            .iter()
                            .position(|b| b.event == Event::Go(Page::Home))
                    })
            } else {
                FRAME.with_borrow(|(old, _)| {
                    let caption = self
                        .pending_focus
                        .as_ref()
                        .or_else(|| prior.and_then(|i| old.buttons.get(i)).map(|b| &b.caption));
                    scene
                        .buttons
                        .iter()
                        .position(|b| Some(&b.caption) == caption)
                })
            };
            self.page = m.page;
            if !locked {
                self.pending_focus = None;
            }
            let visible = IsWindowVisible(self.hwnd) != 0;
            if visible {
                SendMessageW(self.hwnd, WM_SETREDRAW, 0, 0);
            }
            self.clear();
            for (idx, b) in scene.buttons.iter().enumerate() {
                let child = self.control(b.rect, FIRST + idx, &b.accessible_name(), false)?;
                if locked {
                    EnableWindow(child, 0);
                }
            }
            if let Some(&(Area(x, y, w, h), ref text)) = scene.document.as_ref() {
                self.face = font(16, Layout::Left, self.dpi);
                let doc = self.control(Area(x, y, w - 16, h), DOC, text, true)?;
                SendMessageW(doc, WM_SETFONT, self.face as usize, 0);
                SendMessageW(
                    doc,
                    EM_SETMARGINS,
                    3,
                    (px(12, self.dpi) + px(4, self.dpi) * 65536) as isize,
                );
                self.scroll = scroll::Scroll::new(doc, Area(x + w - 16, y, 16, h), self.face);
                scene.thumb = self.scroll.as_ref().map(scroll::Scroll::thumb);
            }
            FRAME.with_borrow_mut(|frame| *frame = (scene, self.dpi));
            if visible {
                SendMessageW(self.hwnd, WM_SETREDRAW, 1, 0);
            }
            RedrawWindow(
                self.hwnd,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
            if !locked
                && visible
                && GetActiveWindow() == self.hwnd
                && let Some(index) = target
            {
                SetFocus(self.controls[index]);
            }
        }
        Ok(())
    }

    fn hover(&mut self) {
        let next = under_pointer();
        if next != self.hover {
            for child in [next, self.hover] {
                if self.controls.contains(&child) {
                    // SAFETY: 只刷新本窗口的按钮。
                    unsafe {
                        InvalidateRect(child, ptr::null(), 0);
                    }
                }
            }
            self.hover = next;
        }
    }

    fn event(&self, id: usize, source: LPARAM) -> Option<Event> {
        if id == 0 {
            return Some(Event::Close);
        }
        let idx = id.checked_sub(FIRST)?;
        if self.controls.get(idx).copied() != Some(source as HWND) {
            return None;
        }
        FRAME.with_borrow(|(scene, _)| scene.buttons.get(idx).map(|b| b.event))
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.clear();
        // SAFETY: 定时器和窗口只由当前线程创建、销毁。
        unsafe {
            KillTimer(self.hwnd, 1);
            DestroyWindow(self.hwnd);
        }
        smooth::Renderer::release();
    }
}

fn dispatch(
    win: &Window,
    m: &mut Model,
    event: Event,
    worker: &mut Option<JoinHandle<Result<Report>>>,
) {
    m.message.clear();
    m.error = false;
    match event {
        Event::Go(page) => {
            if page == Page::Confirm(super::Action::Update) {
                let Some(target) = m.offer() else { return };
                m.target = Some(target);
            } else {
                m.target = None;
            }
            m.page = page;
            m.snapshot = Snapshot::read(&m.root);
            if page == Page::Diagnostics {
                *worker = Some(m.run(Event::Check));
            }
        }
        Event::Latest => m.check_latest(),
        Event::Topic(index) => m.topic = index,
        Event::Record(index) => m.record = index,
        Event::Copy => {
            // SAFETY: 只复制当前页的只读诊断报告，使用系统文本框的 Unicode 剪贴板支持。
            unsafe {
                let doc = GetDlgItem(win.hwnd, DOC as i32);
                SendMessageW(doc, EM_SETSEL, 0, -1);
                SendMessageW(doc, WM_COPY, 0, 0);
                SendMessageW(doc, EM_SETSEL, 0, 0);
            }
            m.message = "报告已复制".into();
        }
        Event::Check | Event::Run(_) => *worker = Some(m.run(event)),
        Event::Close => {}
    }
}

/// 主消息循环只轮询后台任务是否结束，永不在 UI 线程等待安装或诊断。
pub(super) fn run(mut m: Model) -> Result<()> {
    let mut win = Window::create(if m.payload.is_some() {
        "Codex Theme 安装与维护"
    } else {
        "Codex Theme"
    })?;
    let mut worker = if !m.snapshot.present || m.page == Page::Diagnostics {
        Some(m.run(Event::Check))
    } else {
        None
    };
    if m.automatic_due() {
        m.check_latest();
    }
    win.draw(&m)?;
    let hwnd = win.hwnd;
    let mut refreshed = Instant::now();
    // SAFETY: 主循环及窗口均属于当前 GUI 线程。任务进行时禁止关闭或重复提交。
    unsafe {
        if SetTimer(hwnd, 1, 100, None) == 0 {
            return Err(FAILED.into());
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if input_mode(msg.message, msg.wParam) {
                let focused = GetFocus();
                if win.controls.contains(&focused) {
                    InvalidateRect(focused, ptr::null(), 0);
                }
            }
            if let Some(scroll) = &mut win.scroll
                && scroll.handle(hwnd, win.dpi, &msg)
            {
                continue;
            }
            match msg.message {
                WM_TIMER if msg.hwnd == hwnd => {
                    win.hover();
                    if m.automatic_due() {
                        m.check_latest();
                        win.draw(&m)?;
                    } else if m.poll_latest() {
                        win.draw(&m)?;
                    }
                    if worker.as_ref().is_some_and(JoinHandle::is_finished)
                        && let Some(job) = worker.take()
                    {
                        let result = job.join().map_err(|_| "后台任务中断。")?;
                        m.finish(result);
                        refreshed = Instant::now();
                        win.draw(&m)?;
                    } else if worker.is_none()
                        && m.page == Page::Home
                        && m.snapshot.present
                        && !m.error
                        && refreshed.elapsed() >= Duration::from_secs(2)
                    {
                        refreshed = Instant::now();
                        let next = Snapshot::read(&m.root);
                        if next != m.snapshot || !m.message.is_empty() {
                            if next.cached != m.snapshot.cached && next.cached.is_some() {
                                // 后台服务可能刚完成检查，用新结果替换上次查询失败的消息。
                                m.latest = None;
                            }
                            m.message.clear();
                            m.snapshot = next;
                            win.draw(&m)?;
                        }
                    }
                }
                SCALE if msg.hwnd == hwnd => {
                    win.dpi = resize(hwnd, false);
                    win.draw(&m)?;
                }
                CLICK if msg.hwnd == hwnd => {
                    if let Some(event) = win.event(msg.wParam, msg.lParam) {
                        if event == Event::Close && !matches!(m.busy, Some(Event::Run(_))) {
                            break;
                        }
                        if worker.is_none() {
                            dispatch(&win, &mut m, event, &mut worker);
                            win.draw(&m)?;
                        }
                    }
                }
                WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize && worker.is_none() => {
                    if m.error {
                        m.error = false;
                        m.message.clear();
                        win.draw(&m)?;
                        continue;
                    }
                    if matches!(m.page, Page::Home | Page::Removed | Page::Welcome) {
                        break;
                    }
                    m.page = m.page.back();
                    m.target = None;
                    m.message.clear();
                    win.draw(&m)?;
                }
                WM_KEYDOWN
                    if msg.wParam == VK_RETURN as usize
                        && GetDlgCtrlID(msg.hwnd) >= FIRST as i32 =>
                {
                    SendMessageW(msg.hwnd, BM_CLICK, 0, 0);
                }
                _ => {
                    if IsDialogMessageW(hwnd, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
    Ok(())
}
