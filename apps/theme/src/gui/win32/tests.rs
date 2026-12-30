//! 不显示窗口、不读取实际配置，在内存位图中验证各页面与真实按钮的布局。
use super::*;
use crate::{deployment::Mode, gui::Action, release};

fn notice(v: &str) -> release::Notice {
    release::Notice {
        version: v.into(),
        identity: Some(format!("{v}@sha256:{}", "a".repeat(64))),
        checked: std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_secs(),
    }
}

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
            title: "Microsoft Store 版  26.1218.6710.0".into(),
            ..Report::default()
        },
        ..Model::default()
    }
}

fn render(model: &Model, dpi: i32) -> Vec<u8> {
    render_focused(model, dpi, None)
}

fn render_focused(model: &Model, dpi: i32, focused: Option<&str>) -> Vec<u8> {
    let mut scene = Scene::build(model);
    let mut window = None;
    if scene.document.is_some() {
        let mut win = Window::create("文档预览").unwrap();
        win.dpi = dpi;
        win.draw(model).unwrap();
        scene.thumb = FRAME.with_borrow(|(scene, _)| scene.thumb);
        window = Some(win);
    }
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
        if let Some(win) = window.as_ref() {
            let saved = SaveDC(dc);
            let r = rect(scene.document.as_ref().unwrap().0, dpi);
            SetViewportOrgEx(dc, r.left, r.top, ptr::null_mut());
            SendMessageW(
                GetDlgItem(win.hwnd, DOC as _),
                WM_PRINTCLIENT,
                dc as _,
                PRF_CLIENT as _,
            );
            RestoreDC(dc, saved);
        }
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
                } else if Some(b.caption.as_str()) == focused {
                    ODS_FOCUS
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
fn mouse_return_does_not_leave_a_focus_ring() {
    let m = sample(true);
    let plain = render(&m, 96);
    let returned = || render_focused(&m, 96, Some("程序维护"));
    input_mode(WM_KEYDOWN, VK_TAB as usize);
    assert!(returned() != plain, "键盘切换时须显示焦点环");
    input_mode(WM_LBUTTONDOWN, 0);
    assert!(returned() == plain, "鼠标返回后不应留下焦点环");
}

#[test]
fn about_separates_installed_binary_and_published_versions() {
    let mut m = sample(true);
    m.page = Page::About;
    m.snapshot.version = Some("0.9.0".into());
    let labels = |model: &Model| {
        let scene = Scene::build(model);
        assert!(scene.buttons.iter().any(|b| b.event == Event::Latest));
        scene
            .parts
            .into_iter()
            .filter_map(|p| match p {
                view::Part::Text(_, t, _, _, _) => Some(t),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let before = labels(&m);
    assert!(before.contains("已安装服务 v0.9.0") && before.contains("尚未检查"));
    assert!(before.contains(&format!("当前安装包 v{}", release::CURRENT)));
    m.payload = None;
    for (v, hint) in [
        ("0.10.0", "有新版本"),
        ("0.9.0", "已是最新"),
        ("0.8.0", "本机版本较新"),
    ] {
        m.latest = Some(Ok(notice(v)));
        let result = labels(&m);
        assert!(
            result.contains("当前管理器")
                && result.contains(hint)
                && result.contains(&format!("最新正式版 v{v}"))
        );
    }
    m.latest = Some(Err("无法连接".into()));
    assert!(labels(&m).contains("无法连接") && !labels(&m).contains("已是最新"));
    m.snapshot.version = None;
    assert!(labels(&m).contains("版本未知"));
    m.snapshot.present = false;
    assert!(labels(&m).contains("未安装"));
}

#[test]
fn service_status_distinguishes_connection_from_process_state() {
    use view::Part;
    let mut model = sample(true);
    model.snapshot.safe = true;
    model.message = "服务已重启".into();
    for (running, raw, detail, color) in [
        (
            true,
            "已连接 · 在 ChatGPT 设置的 Codex Theme 中管理主题与清单",
            "已连接 ChatGPT",
            view::GOOD,
        ),
        (true, "等待 ChatGPT 启动", "等待 ChatGPT 启动", view::ACCENT),
        (true, "", "正在连接 ChatGPT…", view::ACCENT),
        (
            true,
            "请完全退出并重新打开 ChatGPT",
            "请完全退出并重新打开 ChatGPT",
            0x996000,
        ),
        (false, "已连接 ChatGPT", "未连接 ChatGPT", view::MUTED),
    ] {
        model.snapshot.running = running;
        model.snapshot.status = raw.into();
        let scene = Scene::build(&model);
        let expected_title = if running {
            "服务运行中"
        } else {
            "服务已停止"
        };
        for label in [expected_title, detail, "安全模式", "服务已重启"] {
            assert!(
                scene
                    .parts
                    .iter()
                    .any(|p| matches!(p,Part::Text(_,text,..) if text==label)),
                "{label}"
            );
        }
        assert!(
            scene
                .parts
                .iter()
                .any(|p| matches!(p,Part::Fill(Area(36,40,64,64),c,32) if *c==color))
        );
        for dpi in [96, 120, 144, 192] {
            let pixels = render(&model, dpi);
            let width = px(view::WIDTH, dpi);
            let height = px(view::HEIGHT, dpi);
            let pixel = |x, y| {
                let i = ((height - 1 - px(y, dpi)) * width + px(x, dpi)) as usize * 4;
                u32::from_le_bytes(pixels[i..i + 4].try_into().unwrap()) & 0xffffff
            };
            assert_eq!(pixel(44, 72), color, "{raw} {dpi}");
            if color == view::ACCENT {
                // 时钟的两根指针在分数缩放下也应可见。
                assert_eq!(pixel(68, 66), view::PAPER);
                assert_eq!(pixel(73, 72), view::PAPER);
            }
        }
    }
}

#[test]
fn smooth_edges_at_each_dpi() {
    for dpi in [96, 120, 144, 192] {
        let mut model = sample(true);
        let pixels = render(&model, dpi);
        model.page = Page::Settings;
        let settings = render(&model, dpi);
        let width = px(view::WIDTH, dpi);
        let height = px(view::HEIGHT, dpi);
        let region = |area| {
            let r = rect(area, dpi);
            (r.top..r.bottom).flat_map(move |y| {
                (r.left..r.right).map(move |x| ((height - 1 - y) * width + x) as usize * 4)
            })
        };
        // 首页状态图形、面板和设置开关的边缘都应有过渡像素。
        for (area, ink, paper, buffer) in [
            (Area(36, 40, 32, 32), view::GOOD, 0xdceedd, &pixels),
            (Area(24, 144, 8, 8), view::PAPER, view::BACKGROUND, &pixels),
            (Area(540, 113, 11, 11), view::ACCENT, view::PAPER, &settings),
        ] {
            // 排除接近纯色的像素，按当前配色检测红色通道的中间覆盖率。
            let low = (ink.min(paper) >> 16) as u8;
            let high = (ink.max(paper) >> 16) as u8;
            let margin = (high - low) / 8;
            let blended = region(area)
                .filter(|&i| (low + margin..high - margin).contains(&buffer[i + 2]))
                .count();
            assert!(blended >= 3, "{dpi} {area:?} 过渡像素 {blended}");
        }
        // 深色文字和图标在浅色背景上，灰度抗锯齿不会产生红色溢边。
        for area in [
            Area(128, 34, 168, 44),
            Area(128, 81, 232, 54),
            Area(48, 157, 164, 24),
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
            Page::Settings,
            Page::Diagnostics,
            Page::Maintenance,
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
                        .any(|p| p[..3] == view::BACKGROUND.to_le_bytes()[..3]),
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
fn home_and_maintenance_keep_their_own_actions() {
    let mut m = sample(true);
    for running in [false, true] {
        m.snapshot.running = running;
        let home = Scene::build(&m);
        let has = |event| home.buttons.iter().any(|b| b.event == event);
        assert!(has(Event::Go(Page::Maintenance)));
        assert_eq!(has(Event::Run(Action::Start)), !running);
        assert_eq!(has(Event::Run(Action::Restart)), running);
        assert_eq!(has(Event::Go(Page::Confirm(Action::Stop))), running);
        assert!(!has(Event::Go(Page::Confirm(Action::Uninstall))));
        assert_eq!(
            home.buttons
                .iter()
                .filter(|b| matches!(b.style, view::Style::Switch(_)))
                .count(),
            0
        );
        assert!(has(Event::Go(Page::Settings)) && has(Event::Latest));
    }
    m.page = Page::Maintenance;
    for payload in [None, Some(b"sample".as_slice())] {
        for backup in [false, true] {
            m.payload = payload;
            m.snapshot.backup = backup;
            let menu = Scene::build(&m);
            let has = |action| {
                menu.buttons
                    .iter()
                    .any(|b| b.event == Event::Go(Page::Confirm(action)))
            };
            assert!(has(Action::Repair) && has(Action::Uninstall));
            assert_eq!(has(Action::Rollback), backup);
            assert_eq!(
                has(Action::Install(Some(Mode::ServiceOnly))),
                payload.is_some()
            );
            assert_eq!(menu.buttons[0].event, Event::Go(Page::Home));
            for button in &menu.buttons[1..] {
                let Event::Go(Page::Confirm(action)) = button.event else {
                    panic!("维护操作缺少确认")
                };
                m.page = Page::Confirm(action);
                let confirm = Scene::build(&m);
                assert_eq!(confirm.buttons[0].event, Event::Go(Page::Maintenance));
                assert_eq!(confirm.buttons[1].event, Event::Run(action));
                assert_eq!(m.page.back(), Page::Maintenance);
                m.page = Page::Maintenance;
            }
        }
    }
}

#[test]
fn home_prioritizes_available_updates_and_pins_the_confirmed_version() {
    use crate::gui::updates::Offer;
    let mut m = sample(true);
    m.snapshot.version = Some("0.1.0".into());
    assert_eq!(m.offer(), Some(Offer::Embedded));
    m.snapshot.cached = Some(notice(release::CURRENT));
    assert_eq!(m.offer(), Some(Offer::Embedded));
    m.snapshot.cached = Some(notice("90.0.0"));
    let original = m.offer().unwrap();
    assert!(matches!(&original,Offer::Online{version,..} if version=="90.0.0"));
    let home = Scene::build(&m);
    let update = home
        .buttons
        .iter()
        .find(|b| b.caption == "立即更新")
        .unwrap();
    assert_eq!(update.event, Event::Go(Page::Confirm(Action::Update)));
    assert_eq!(update.style, view::Style::Primary);
    assert_eq!(update.background, view::PAPER);
    assert_eq!(
        home.buttons
            .iter()
            .find(|b| b.event == Event::Latest)
            .unwrap()
            .background,
        view::PAPER
    );
    for dpi in [96, 120, 144, 192] {
        render(&m, dpi);
    }
    let root = tempfile::tempdir().unwrap();
    m.root = root.path().to_owned();
    let win = Window::create("版本确认测试").unwrap();
    let mut worker = None;
    dispatch(&win, &mut m, update.event, &mut worker);
    assert!(worker.is_none());
    m.snapshot.cached = Some(notice("91.0.0"));
    assert_eq!(m.target, Some(original));
    let confirm = Scene::build(&m);
    assert!(
        confirm
            .parts
            .iter()
            .any(|p| matches!(p,view::Part::Text(_,s,..) if s.contains("90.0.0")))
    );
    assert_eq!(confirm.buttons[0].event, Event::Go(Page::Home));
    assert_eq!(confirm.buttons[1].event, Event::Run(Action::Update));
    dispatch(&win, &mut m, confirm.buttons[0].event, &mut worker);
    assert!(m.target.is_none() && worker.is_none());
}

#[test]
fn home_checks_only_when_enabled_and_never_claims_current_after_failure() {
    let mut m = sample(true);
    m.payload = None;
    assert!(!m.automatic_due());
    m.snapshot.auto = true;
    assert_eq!(m.automatic_due(), !release::REPOSITORY.is_empty());
    m.snapshot.cached = Some(notice(release::CURRENT));
    assert!(!m.automatic_due() && m.offer().is_none());
    let contains = |m: &Model, label: &str| {
        Scene::build(m)
            .parts
            .iter()
            .any(|p| matches!(p,view::Part::Text(_,s,..) if s.contains(label)))
    };
    assert!(contains(&m, "已是最新"));
    m.snapshot.cached.as_mut().unwrap().checked = 1;
    assert!(!contains(&m, "已是最新"));
    assert_eq!(m.automatic_due(), !release::REPOSITORY.is_empty());
    m.latest = Some(Err("离线".into()));
    assert!(contains(&m, "离线") && !contains(&m, "已是最新"));
    m.latest = None;
    let mut unsigned = notice("90.0.0");
    unsigned.identity = None;
    m.snapshot.cached = Some(unsigned);
    assert!(m.offer().is_none() && contains(&m, "使用新版安装包"));
    m.snapshot.cached = Some(notice("90.0.0"));
    m.snapshot.mode = None;
    assert!(m.offer().is_none());
    m.snapshot.version = None;
    assert!(m.offer().is_none() && contains(&m, "本机版本未知"));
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
            "启动 ChatGPT 时自动连接，已开启",
            Event::Go(Page::Confirm(Action::Link(false))),
        ),
        ("安全模式，已关闭", Event::Run(Action::Safe(true))),
        ("自动检查更新，已关闭", Event::Run(Action::AutoCheck(true))),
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
        assert!(bounds.right >= px(560, win.dpi) && bounds.bottom >= px(63, win.dpi));
        assert_eq!(win.event(FIRST + idx, child as LPARAM), Some(expected));
    }
    m.busy = Some(Event::Run(Action::Login(false)));
    win.draw(&m).unwrap();
    let busy = Scene::build(&m);
    assert_eq!(busy.buttons.len(), scene.buttons.len());
    for (idx, b) in busy.buttons.iter().enumerate() {
        assert_eq!(b.rect, scene.buttons[idx].rect);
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
        let help = Scene::build(&m);
        assert!(help.document.unwrap().1.contains("第一次连接"));
        assert_eq!(help.buttons.len(), 7);
        let first = GetWindowTextLengthW(GetDlgItem(win.hwnd, DOC as i32));
        m.topic = 4;
        win.draw(&m).unwrap();
        assert!(
            Scene::build(&m)
                .document
                .unwrap()
                .1
                .contains("diagnostics.db")
        );
        assert_ne!(
            GetWindowTextLengthW(GetDlgItem(win.hwnd, DOC as i32)),
            first
        );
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
        ("settings", true, Page::Settings, 96),
        ("upgrade", true, Page::Home, 96),
        ("available", true, Page::Home, 96),
        ("current", true, Page::Home, 96),
        ("offline", true, Page::Home, 96),
        ("manager", true, Page::Home, 96),
        ("maintenance", true, Page::Maintenance, 96),
        ("manage-125", true, Page::Home, 120),
        ("stopped", true, Page::Home, 96),
        ("waiting", true, Page::Home, 96),
        ("attention", true, Page::Home, 96),
        ("restarting", true, Page::Home, 96),
        ("about", true, Page::About, 96),
        ("help", true, Page::Help, 96),
        ("help-125", true, Page::Help, 120),
        ("diagnostics", true, Page::Diagnostics, 96),
        ("confirm", true, Page::Confirm(Action::Stop), 96),
        ("welcome", true, Page::Welcome, 96),
    ] {
        let mut model = sample(installed);
        model.page = page;
        match name {
            "waiting" => model.snapshot.status = "等待 ChatGPT 启动".into(),
            "attention" => {
                model.snapshot.safe = true;
                model.snapshot.status = "请完全退出并重新打开 ChatGPT".into();
            }
            "restarting" => model.busy = Some(Event::Run(Action::Restart)),
            "upgrade" => model.snapshot.version = Some("0.12.0".into()),
            "available" => {
                model.payload = None;
                model.snapshot.version = Some("0.12.0".into());
                model.latest = Some(Ok(notice(release::CURRENT)));
            }
            "current" => model.latest = Some(Ok(notice(release::CURRENT))),
            "offline" => {
                model.latest = Some(Err(
                    "无法连接 GitHub Releases，请检查网络或使用离线安装包。".into(),
                ))
            }
            _ => {}
        }
        if page == Page::Diagnostics {
            model.report.text = format!(
                "2026-12-30 15:41:28   ·   服务 v{}\r\n面板与主题样式已生效\r\n\r\n【正常】 常驻服务正在运行。\r\n\r\n【正常】 已启用登录自动启动。\r\n\r\n【正常】 已启用自动连接。\r\n\r\n【正常】 官方启动别名可用。\r\n\r\n【正常】 商店客户端有适配样本。\r\n\r\n【正常】 已连接 ChatGPT。",
                release::CURRENT
            );
            model.report.older = vec!["旧报告".into(); 3];
        }
        if name == "manager" {
            model.payload = None;
            model.snapshot.backup = false;
        }
        if name == "stopped" {
            model.snapshot.running = false;
            model.snapshot.status.clear();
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
