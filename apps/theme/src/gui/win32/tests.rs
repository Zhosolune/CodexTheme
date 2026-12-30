//! 不显示窗口、不读取实际配置，在内存位图中验证各页面与真实按钮的布局。
use super::*;
use crate::{deployment::Mode, gui::Action, release};

fn sample(installed: bool) -> Model {
    Model {
        root: r"C:\Users\Demo\.codex\codex-theme".into(),
        payload: Some(b"sample"),
        snapshot: if installed {
            Snapshot {
                present: true,
                mode: Some(Mode::Full),
                version: Some(release::CURRENT.into()),
                running: true,
                status: "已连接 · 在 ChatGPT 设置的 Codex Theme 中管理主题与清单".into(),
                login: true,
                linked: true,
                backup: true,
                ..Default::default()
            }
        } else {
            Snapshot::default()
        },
        report: Report {
            title: "已找到 Microsoft Store 版 ChatGPT  26.1218.6710.0".into(),
            ..Report::default()
        },
        ..Model::default()
    }
}

fn render(model: &Model, dpi: i32) -> Vec<u8> {
    let scene = Scene::build(model);
    let width = px(view::WIDTH, dpi);
    let height = px(view::HEIGHT, dpi);
    // SAFETY: 32 位 DIB 由本测试独占，复制后再释放画布。
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        assert!(!bits.is_null());
        let old = SelectObject(dc, bmp);
        let p = Painter { dc, dpi };
        p.scene(&scene);
        for (idx, b) in scene.buttons.iter().enumerate() {
            let r = rect(b.rect, dpi);
            assert!(r.left >= 0 && r.top >= 0 && r.right <= width && r.bottom <= height);
            for previous in &scene.buttons[..idx] {
                let q = rect(previous.rect, dpi);
                assert!(
                    r.left >= q.right
                        || r.right <= q.left
                        || r.top >= q.bottom
                        || r.bottom <= q.top,
                    "按钮重叠 {}",
                    b.caption
                );
            }
            assert!(r.right - r.left > px(b.caption.chars().count() as i32 * 14, dpi));
            SetViewportOrgEx(dc, r.left, r.top, ptr::null_mut());
            p.button(
                b,
                if model.busy.is_some() {
                    ODS_DISABLED
                } else {
                    0
                },
                false,
            );
        }
        GdiFlush();
        let data =
            std::slice::from_raw_parts(bits as *const u8, (width * height * 4) as usize).to_owned();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        data
    }
}

#[test]
fn smooth_edges_at_each_dpi() {
    for dpi in [96, 120, 144, 192] {
        let pixels = render(&sample(true), dpi);
        let width = px(view::WIDTH, dpi);
        let height = px(view::HEIGHT, dpi);
        let region = |area| {
            let r = rect(area, dpi);
            (r.top..r.bottom).flat_map(move |y| {
                (r.left..r.right).map(move |x| ((height - 1 - y) * width + x) as usize * 4)
            })
        };
        // 圆点和主按钮左上角应有覆盖率介于前景与背景之间的像素。
        for area in [Area(250, 134, 10, 10), Area(224, 272, 8, 8)] {
            let blended = region(area)
                .filter(|&i| (90..200).contains(&pixels[i + 2]))
                .count();
            assert!(blended >= 3, "{dpi} {area:?} 过渡像素 {blended}");
        }
        // 深蓝文字和图标在浅色背景上，灰度抗锯齿不会产生红色溢边。
        for area in [
            Area(224, 24, 560, 38),
            Area(224, 64, 560, 24),
            Area(25, 104, 25, 44),
        ] {
            let mut ink = 0;
            let mut blended = 0;
            let mut fringe = 0;
            for i in region(area) {
                ink += usize::from(pixels[i + 2] < 175);
                blended += usize::from((115..215).contains(&pixels[i + 2]));
                fringe += usize::from(pixels[i + 2] > pixels[i].saturating_add(5));
            }
            assert!(
                ink > 10 && blended > 5 && fringe == 0,
                "{dpi} {area:?} 着色 {ink} 过渡 {blended} 彩边 {fringe}"
            );
        }
    }
}

#[test]
fn headless_pages_and_dpi() {
    for installed in [false, true] {
        let mut m = sample(installed);
        for page in [
            Page::Home,
            Page::Diagnostics,
            Page::Settings,
            Page::Welcome,
            Page::Help,
            Page::About,
            Page::Confirm(Action::Stop),
            Page::Confirm(Action::Uninstall),
            Page::Removed,
        ] {
            m.page = page;
            let scene = Scene::build(&m);
            assert_eq!(
                scene
                    .parts
                    .iter()
                    .filter(|part| matches!(part, view::Part::Text(_, _, _, _, Layout::Title)))
                    .count(),
                1,
                "{page:?} 仅主标题加粗"
            );
            for dpi in [96, 120, 144, 192] {
                let pixels = render(&m, dpi);
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[..3] == view::RAIL.to_le_bytes()[..3]),
                    "{page:?} {dpi}"
                );
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[0] < 110 && p[1] < 110 && p[2] < 110)
                        .take(100)
                        .count()
                        >= 100,
                    "{page:?} {dpi}"
                );
            }
        }
    }
}

#[test]
fn settings_rows_keep_names_actions_and_positions() {
    let mut win = Window::create("Codex Theme 设置行测试").unwrap();
    let mut m = sample(true);
    m.page = Page::Settings;
    win.draw(&m).unwrap();
    let scene = Scene::build(&m);
    for (caption, expected) in [
        ("登录自动启动，已开启", Event::Run(Action::Login(false))),
        (
            "原版图标联动，已开启",
            Event::Go(Page::Confirm(Action::Link(false))),
        ),
        ("安全模式，已关闭", Event::Run(Action::Safe(true))),
    ] {
        let idx = scene
            .buttons
            .iter()
            .position(|b| b.accessible_name() == caption)
            .unwrap();
        let child = win.controls[idx];
        let mut name = [0; 64];
        let mut bounds = RECT::default();
        // SAFETY: 只读取隐藏窗口的原生按钮，不提交设置变更。
        unsafe {
            let n = GetWindowTextW(child, name.as_mut_ptr(), name.len() as i32);
            assert_eq!(String::from_utf16_lossy(&name[..n as usize]), caption);
            assert_ne!(GetClientRect(child, &mut bounds), 0);
        }
        assert!(bounds.right >= px(560, win.dpi) && bounds.bottom >= px(94, win.dpi));
        assert_eq!(win.event(FIRST + idx, child as LPARAM), Some(expected));
    }
    m.busy = Some(Event::Run(Action::Login(false)));
    win.draw(&m).unwrap();
    let busy = Scene::build(&m);
    assert_eq!(busy.buttons.len(), scene.buttons.len());
    for (idx, b) in busy.buttons.iter().enumerate() {
        let before = rect(scene.buttons[idx].rect, win.dpi);
        let after = rect(b.rect, win.dpi);
        assert_eq!(
            (before.left, before.top, before.right, before.bottom),
            (after.left, after.top, after.right, after.bottom)
        );
        // SAFETY: 控件仍归本测试窗口所有。
        assert_eq!(unsafe { IsWindowEnabled(win.controls[idx]) }, 0);
    }
    m.busy = None;
    m.page = Page::Confirm(Action::Link(false));
    let confirm = Scene::build(&m);
    assert_eq!(m.page.back(), Page::Settings);
    assert_eq!(
        confirm
            .buttons
            .iter()
            .find(|b| b.caption == "取消")
            .unwrap()
            .event,
        Event::Go(Page::Settings)
    );
    assert_eq!(
        confirm.buttons.last().unwrap().event,
        Event::Run(Action::Link(false))
    );
    assert_eq!(Page::Confirm(Action::Stop).back(), Page::Home);
}

#[test]
fn closing_the_manager_never_confirms_stop() {
    let mut win = Window::create("Codex Theme 关闭测试").unwrap();
    let mut m = sample(true);
    m.payload = None;
    for page in [Page::Home, Page::Confirm(Action::Stop)] {
        m.page = page;
        win.draw(&m).unwrap();
        let stop = Scene::build(&m)
            .buttons
            .iter()
            .position(|b| b.caption == "停止服务")
            .unwrap();
        let expected = if page == Page::Home {
            Event::Go(Page::Confirm(Action::Stop))
        } else {
            Event::Run(Action::Stop)
        };
        assert_eq!(
            win.event(FIRST + stop, win.controls[stop] as LPARAM),
            Some(expected)
        );
        // SAFETY: 只读取本测试隐藏窗口的关闭事件，不执行停服动作。
        unsafe {
            SendMessageW(win.hwnd, WM_CLOSE, 0, 0);
            let mut msg = MSG::default();
            assert_ne!(PeekMessageW(&mut msg, win.hwnd, CLICK, CLICK, PM_REMOVE), 0);
            assert_eq!(win.event(msg.wParam, msg.lParam), Some(Event::Close));
        }
    }
}

#[test]
fn hidden_controls_route_commands_without_showing_window() {
    let mut win = Window::create("Codex Theme 隔离窗口测试").unwrap();
    let mut m = sample(false);
    win.draw(&m).unwrap();
    let index = win.controls.len() - 1;
    let button = win.controls[index];
    // SAFETY: 消息只发送给本测试的不可见按钮，不启动任何后台任务。
    unsafe {
        assert_eq!(IsWindowVisible(win.hwnd), 0);
        SendMessageW(button, BM_CLICK, 0, 0);
        let mut msg = MSG::default();
        assert_ne!(PeekMessageW(&mut msg, win.hwnd, CLICK, CLICK, PM_REMOVE), 0);
        assert_eq!(
            win.event(msg.wParam, msg.lParam),
            Some(Event::Run(Action::Install(Some(Mode::Full))))
        );
        m.page = Page::Help;
        win.draw(&m).unwrap();
        assert!(GetWindowTextLengthW(GetDlgItem(win.hwnd, DOC as i32)) > 300);
        assert_eq!(IsWindowVisible(win.hwnd), 0);
    }
}

#[test]
#[ignore = "生成不含真实个人数据的界面预览，仅写入指定的本轮预览目录"]
fn render_previews() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("THEME_PREVIEW_DIR").unwrap());
    for (name, installed, page, dpi) in [
        ("install", false, Page::Home, 96),
        ("manage", true, Page::Home, 96),
        ("manager", true, Page::Home, 96),
        ("settings", true, Page::Settings, 96),
        ("settings-125", true, Page::Settings, 120),
        ("confirm", true, Page::Confirm(Action::Stop), 96),
        ("welcome", true, Page::Welcome, 96),
    ] {
        let mut model = sample(installed);
        model.page = page;
        if name == "manager" {
            model.payload = None;
            model.snapshot.backup = false;
        }
        let pixels = render(&model, dpi);
        let mut f = std::fs::File::create_new(dir.join(format!("{name}.bmp"))).unwrap();
        f.write_all(b"BM").unwrap();
        for value in [
            54 + pixels.len() as u32,
            0,
            54,
            40,
            px(view::WIDTH, dpi) as u32,
            px(view::HEIGHT, dpi) as u32,
            0x00200001,
            0,
            pixels.len() as u32,
            0,
            0,
            0,
            0,
        ] {
            f.write_all(&value.to_le_bytes()).unwrap();
        }
        f.write_all(&pixels).unwrap();
    }
}
