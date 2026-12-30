//! 固定逻辑坐标由窗口按显示器 DPI 缩放。按钮保留系统焦点、Tab 导航与可访问名称。
use super::{Action, Event, Mode, Model, Page};
use crate::release;

pub(super) const WIDTH: i32 = 816;
pub(super) const HEIGHT: i32 = 570;
pub(super) const INK: u32 = 0x1c2536;
pub(super) const MUTED: u32 = 0x556278;
pub(super) const ACCENT: u32 = 0x4551c4;
pub(super) const DANGER: u32 = 0xb33544;
pub(super) const PAPER: u32 = 0xffffff;
pub(super) const RAIL: u32 = 0xf5f6fa;
pub(super) const PALE: u32 = 0xe4e8ff;
pub(super) const LINE: u32 = 0xe1e5ed;
pub(super) const SURFACE: u32 = 0xf5f7fc;
pub(super) const OUTLINE: u32 = 0xcbd2df;
const GOOD: u32 = 0x047762;

#[derive(Clone, Copy, Debug)]
pub(super) struct Area(pub i32, pub i32, pub i32, pub i32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Style {
    Nav,
    Selected,
    Primary,
    Secondary,
    Destructive,
    Switch { on: bool, note: &'static str },
}
pub(super) struct Button {
    pub rect: Area,
    pub caption: String,
    pub glyph: char,
    pub event: Event,
    pub style: Style,
}
impl Button {
    pub fn accessible_name(&self) -> String {
        match self.style {
            Style::Switch { on: value, .. } => format!("{}，{}", self.caption, on(value)),
            _ => self.caption.clone(),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Layout {
    Title,
    Left,
    Right,
    Center,
    Icon,
    Block,
}
pub(super) enum Part {
    Fill(Area, u32, i32),
    Text(Area, String, i32, u32, Layout),
    Logo(Area),
}
#[derive(Default)]
pub(super) struct Scene {
    pub parts: Vec<Part>,
    pub buttons: Vec<Button>,
    pub document: Option<(Area, String)>,
}

impl Scene {
    fn fill(&mut self, rect: Area, color: u32, radius: i32) {
        self.parts.push(Part::Fill(rect, color, radius));
    }
    fn text(&mut self, rect: Area, text: impl Into<String>, size: i32, color: u32) {
        let layout = if rect.3 >= size * 2 + 4 {
            Layout::Block
        } else {
            Layout::Left
        };
        self.parts
            .push(Part::Text(rect, text.into(), size, color, layout));
    }
    fn symbol(&mut self, x: i32, y: i32, glyph: char, color: u32) {
        self.parts.push(Part::Text(
            Area(x, y, 24, 24),
            glyph.to_string(),
            18,
            color,
            Layout::Icon,
        ));
    }
    fn button(&mut self, rect: Area, caption: &str, glyph: char, event: Event, style: Style) {
        self.buttons.push(Button {
            rect,
            caption: caption.into(),
            glyph,
            event,
            style,
        });
    }
    fn title(&mut self, s: &str, note: &str) {
        self.parts.push(Part::Text(
            Area(224, 24, 560, 38),
            s.into(),
            24,
            INK,
            Layout::Title,
        ));
        self.text(Area(224, 64, 560, 24), note, 14, MUTED);
    }
    fn row(&mut self, y: i32, glyph: char, title: &str, note: &str) {
        self.fill(Area(240, y, 42, 42), RAIL, 10);
        self.symbol(249, y + 9, glyph, ACCENT);
        self.text(Area(296, y - 4, 475, 24), title, 15, INK);
        self.text(Area(296, y + 22, 470, 24), note, 13, MUTED);
    }
    fn hero(&mut self, a: &str, b: &str) {
        self.fill(Area(224, 108, 560, 132), 0xeff2ff, 12);
        self.text(Area(248, 140, 338, 32), a, 20, INK);
        self.text(Area(248, 180, 338, 24), b, 14, MUTED);
        // 三个重叠的微型窗口用颜色区分主题，避免依赖截图或用户会话。
        for (x, y, bg, fg, accent) in [
            (652, 124, 0x29395f, 0x859fd4, 0xbab4fa),
            (624, 140, 0xb3e3dc, 0x579d96, 0x268474),
            (596, 156, PAPER, 0xc3bff0, 0x7467e0),
        ] {
            self.fill(Area(x, y, 109, 72), bg, 8);
            for dot in 0..3 {
                self.fill(Area(x + 9 + dot * 7, y + 9, 4, 4), fg, 4);
            }
            self.fill(Area(x + 10, y + 23, 26, 39), fg, 4);
            for (offset, width) in [(0, 49), (10, 36), (20, 54), (30, 42)] {
                self.fill(
                    Area(x + 44, y + 25 + offset, width, 4),
                    if offset == 0 { accent } else { fg },
                    4,
                );
            }
        }
    }
    fn sidebar(&mut self, m: &Model) {
        use Page::*;
        let s = &m.snapshot;
        self.fill(Area(0, 0, 192, HEIGHT), RAIL, 0);
        self.fill(Area(191, 0, 1, HEIGHT), LINE, 0);
        self.parts.push(Part::Logo(Area(18, 31, 36, 36)));
        self.text(Area(62, 25, 125, 27), "Codex Theme", 16, INK);
        self.text(
            Area(62, 53, 122, 21),
            format!("v{}", release::CURRENT),
            13,
            MUTED,
        );
        let mut y = 104;
        for (page, title, glyph) in [
            (
                Home,
                if s.present { "服务概览" } else { "安装" },
                '\u{e80f}',
            ),
            (
                Diagnostics,
                if s.present {
                    "运行诊断"
                } else {
                    "环境检查"
                },
                '\u{e9d9}',
            ),
            (Settings, "服务设置", '\u{e713}'),
            (Help, "使用帮助", '\u{e897}'),
            (About, "关于软件", '\u{e946}'),
        ] {
            if page == Settings && !s.present {
                continue;
            }
            let selected = match m.page {
                Confirm(Action::Uninstall) => false,
                Confirm(_) | Welcome | Removed => page == m.page.back(),
                _ => page == m.page,
            };
            self.button(
                Area(12, y, 168, 44),
                title,
                glyph,
                Event::Go(page),
                if selected {
                    Style::Selected
                } else {
                    Style::Nav
                },
            );
            y += 52;
        }
        if s.present {
            self.button(
                Area(12, 456, 168, 44),
                "卸载程序",
                '\u{e74d}',
                Event::Go(Confirm(Action::Uninstall)),
                if m.page == Confirm(Action::Uninstall) {
                    Style::Selected
                } else {
                    Style::Nav
                },
            );
        }
        self.fill(Area(23, 512, 145, 1), LINE, 0);
        let mode = match s.mode {
            Some(Mode::Full) => "完整安装",
            Some(Mode::ServiceOnly) => "仅服务",
            None if s.present => "旧版就地部署",
            None => "当前用户",
        };
        self.text(
            Area(27, 527, 155, 24),
            format!("{mode}  ·  {}", release::ARCH),
            13,
            MUTED,
        );
    }

    fn install(&mut self, m: &Model) {
        self.title("安装 Codex Theme", "适用于 Microsoft Store 版 ChatGPT。");
        self.hero(
            "为 Codex 选择外观",
            "从 23 款主题中选择配色，调整字体和对话宽度。",
        );
        self.text(Area(224, 264, 560, 24), "完整安装", 17, INK);
        self.text(
            Area(224, 296, 560, 24),
            "添加开始菜单入口，将命令加入用户 PATH，并在登录时启动服务。",
            14,
            MUTED,
        );
        self.text(
            Area(224, 324, 560, 22),
            format!("安装到  {}", m.root.display()),
            13,
            MUTED,
        );
        self.fill(Area(224, 365, 560, 1), LINE, 0);
        self.text(
            Area(224, 384, 560, 64),
            "默认开启原版联动。ChatGPT 可能在显示窗口前重开一次，不影响已有窗口。\n其他本机程序可能访问调试端口，请仅在可信电脑安装。",
            14,
            MUTED,
        );
        let failed = m.report.error;
        if m.message.is_empty() {
            self.text(
                Area(224, 454, 560, 43),
                if failed {
                    &m.report.text
                } else {
                    &m.report.title
                },
                13,
                if failed { DANGER } else { GOOD },
            );
        } else {
            self.text(Area(224, 454, 560, 43), &m.message, 13, DANGER);
        }
        self.button(
            Area(224, 502, 136, 44),
            "环境检查",
            '\u{e9d9}',
            Event::Go(Page::Diagnostics),
            Style::Secondary,
        );
        self.button(
            Area(632, 502, 152, 44),
            "立即安装",
            '\u{e896}',
            Event::Run(Action::Install(Some(Mode::Full))),
            Style::Primary,
        );
    }

    fn home(&mut self, m: &Model) {
        let s = &m.snapshot;
        let note = match (s.running, s.mode) {
            (true, Some(Mode::Full)) => {
                "关闭窗口后服务继续运行，可从开始菜单重新打开 Codex Theme。"
            }
            (true, _) => "关闭窗口后服务继续运行，重新打开安装包可查看状态。",
            (false, _) => "启动服务后，可在 ChatGPT 设置中管理主题。",
        };
        self.title("服务概览", note);
        self.fill(Area(224, 108, 560, 148), SURFACE, 12);
        self.fill(
            Area(244, 128, 22, 22),
            if s.running { 0xd2f0e7 } else { LINE },
            11,
        );
        self.fill(
            Area(250, 134, 10, 10),
            if s.running { GOOD } else { MUTED },
            5,
        );
        self.text(
            Area(276, 122, 300, 34),
            if s.running {
                "主题服务运行中"
            } else {
                "主题服务已停止"
            },
            20,
            INK,
        );
        if let Some(version) = &s.version
            && (m.payload.is_some() || version != release::CURRENT)
        {
            self.parts.push(Part::Text(
                Area(586, 126, 174, 26),
                format!("已安装  v{version}"),
                13,
                MUTED,
                Layout::Right,
            ));
        }
        self.text(Area(248, 164, 512, 40), &s.status, 14, MUTED);
        self.fill(Area(248, 208, 512, 1), LINE, 0);
        for (x, label, value) in [
            (248, "登录启动", s.login),
            (436, "原版联动", s.linked),
            (624, "安全模式", s.safe),
        ] {
            self.text(Area(x, 218, 68, 26), label, 13, MUTED);
            self.text(Area(x + 76, 218, 60, 26), on(value), 13, INK);
        }
        if s.running {
            self.button(
                Area(224, 272, 136, 44),
                "重启服务",
                '\u{e777}',
                Event::Run(Action::Restart),
                Style::Primary,
            );
            self.button(
                Area(372, 272, 124, 44),
                "停止服务",
                '\u{e71a}',
                Event::Go(Page::Confirm(Action::Stop)),
                Style::Secondary,
            );
        } else {
            self.button(
                Area(224, 272, 136, 44),
                "启动服务",
                '\u{e768}',
                Event::Run(Action::Start),
                Style::Primary,
            );
        }
        self.button(
            Area(648, 272, 136, 44),
            "运行诊断",
            '\u{e9d9}',
            Event::Go(Page::Diagnostics),
            Style::Secondary,
        );
        let upgrade = m.payload.is_some()
            && s.version.as_deref().and_then(release::version) < release::version(release::CURRENT);
        self.fill(Area(224, 344, 560, 1), LINE, 0);
        let repair = if upgrade {
            "安装此版本"
        } else {
            "修复安装"
        };
        self.text(
            Area(224, 368, 560, 26),
            if upgrade {
                "安装包包含较新版本"
            } else {
                "程序维护"
            },
            17,
            INK,
        );
        self.text(
            Area(224, 400, 560, 24),
            if m.payload.is_none() {
                "使用本地修复包恢复文件，保留个人配置。"
            } else {
                "使用当前安装包恢复程序文件，保留原安装模式。"
            },
            14,
            MUTED,
        );
        self.button(
            Area(224, 444, 136, 44),
            repair,
            '\u{e90f}',
            Event::Go(Page::Confirm(Action::Repair)),
            Style::Secondary,
        );
        if s.backup {
            self.button(
                Area(372, 444, 136, 44),
                "回退上一版",
                '\u{e7a7}',
                Event::Go(Page::Confirm(Action::Rollback)),
                Style::Secondary,
            );
        }
        if m.payload.is_some()
            && let Some(mode) = s.mode
        {
            let (other, caption) = match mode {
                Mode::Full => (Mode::ServiceOnly, "切换为仅服务模式"),
                Mode::ServiceOnly => (Mode::Full, "添加图形管理界面"),
            };
            self.button(
                Area(608, 444, 176, 44),
                caption,
                '\0',
                Event::Go(Page::Confirm(Action::Install(Some(other)))),
                Style::Secondary,
            );
        }
    }

    fn settings(&mut self, m: &Model) {
        self.title(
            "服务设置",
            "仅对当前 Windows 用户生效。主题和字体请在 ChatGPT 中调整。",
        );
        let s = &m.snapshot;
        for (y, glyph, title, note, value, action) in [
            (
                104,
                '\u{e7e8}',
                "登录自动启动",
                "登录 Windows 时自动启动主题服务。",
                s.login,
                Action::Login(!s.login),
            ),
            (
                208,
                '\u{e71b}',
                "原版图标联动",
                "从原版图标启动时自动连接，不影响已有窗口。",
                s.linked,
                Action::Link(!s.linked),
            ),
            (
                312,
                '\u{ea18}',
                "安全模式",
                "暂停个人主题和样式，保留原有配置。",
                s.safe,
                Action::Safe(!s.safe),
            ),
        ] {
            self.fill(Area(224, y + 100, 560, 1), LINE, 0);
            let event = if action == Action::Link(false) {
                Event::Go(Page::Confirm(action))
            } else {
                Event::Run(action)
            };
            self.button(
                Area(216, y, 576, 96),
                title,
                glyph,
                event,
                Style::Switch { on: value, note },
            );
        }
        self.text(
            Area(224, 436, 560, 50),
            "原版联动会打开本机调试端口。关闭联动后，请完全退出 ChatGPT 以关闭本次启动的端口。",
            13,
            MUTED,
        );
    }

    fn welcome(&mut self) {
        self.title(
            "安装成功",
            "主题服务已启动，接下来请在 ChatGPT 中选择主题。",
        );
        self.hero(
            "从原来的图标打开",
            "首次安装会保留官方配色，选中主题后立即生效。",
        );
        self.row(
            265,
            '\u{e711}',
            "保存工作并完全退出已打开的 ChatGPT",
            "请同时退出系统托盘中的 ChatGPT。若未运行，可直接进入下一步。",
        );
        self.row(
            338,
            '\u{e8a7}',
            "从原来的 ChatGPT 图标打开客户端",
            "进入「设置」，在「外观」下方打开 Codex Theme。",
        );
        self.row(
            411,
            '\u{e790}',
            "点击「全部主题」，选择一款喜欢的主题",
            "关闭窗口后服务继续运行。从开始菜单打开 Codex Theme 可查看状态。",
        );
        self.button(
            Area(224, 502, 136, 44),
            "检查连接",
            '\u{e9d9}',
            Event::Go(Page::Diagnostics),
            Style::Secondary,
        );
        self.button(
            Area(648, 502, 136, 44),
            "完成",
            '\u{e73e}',
            Event::Close,
            Style::Primary,
        );
    }

    fn confirm(&mut self, action: Action) {
        use Action::*;
        let (title, note, detail, yes) = match action {
            Uninstall => (
                "卸载 Codex Theme",
                "将停止主题服务并移除本安装的程序和系统入口。",
                "个人主题和外观配置会保留。请完全退出 ChatGPT（含托盘），以关闭本次启动的调试端口。",
                "确认卸载",
            ),
            Stop => (
                "停止主题服务",
                "将停止后台服务，并移除已连接窗口中的主题样式。",
                "只想关闭管理窗口，请点右上角的 ×。\n停服后可在「服务概览」重新启动，下次登录仍按原设置执行。",
                "停止服务",
            ),
            Link(false) => (
                "关闭原版联动",
                "普通启动的 ChatGPT 将不再加载主题。",
                "当前已连接的窗口保持原样。需要重新使用时，请开启联动并完全退出客户端后重开。",
                "关闭联动",
            ),
            Repair => (
                "使用本地文件修复安装",
                "将覆盖程序文件并重新启动服务。",
                "保留个人主题、字体与安装模式。使用较新版安装包修复时，会同时安装该版本。",
                "修复安装",
            ),
            Rollback => (
                "回退上一版",
                "将恢复上一份可用的程序备份，成功后消耗备份。",
                "保留个人数据。若备份来自仅服务版或早期版本，管理界面可能随回退移除。",
                "确认回退",
            ),
            Install(Some(Mode::Full)) => (
                "添加图形管理界面",
                "将安装管理程序并添加开始菜单入口。",
                "保留个人主题和服务设置，重新启动主题服务。",
                "安装完整版",
            ),
            _ => (
                "切换为仅服务模式",
                "将移除管理程序和开始菜单入口。",
                "保留主题服务和命令行工具。可使用 codex-theme uninstall 卸载。",
                "切换模式",
            ),
        };
        self.title(title, note);
        self.fill(Area(224, 112, 560, 164), SURFACE, 12);
        self.text(Area(248, 136, 512, 80), detail, 16, INK);
        self.text(
            Area(248, 228, 512, 24),
            "不会强制关闭现有 ChatGPT 窗口。",
            14,
            MUTED,
        );
        self.button(
            Area(512, 300, 112, 44),
            "取消",
            '\0',
            Event::Go(Page::Confirm(action).back()),
            Style::Secondary,
        );
        self.button(
            Area(636, 300, 148, 44),
            yes,
            '\0',
            Event::Run(action),
            if matches!(action, Uninstall | Stop) {
                Style::Destructive
            } else {
                Style::Primary
            },
        );
    }

    fn diagnostics(&mut self, m: &Model) {
        let title = if m.snapshot.present {
            "运行诊断"
        } else {
            "环境检查"
        };
        self.title(title, "检查结果不包含个人路径、端口、主题名或会话内容。");
        self.text(
            Area(224, 111, 560, 31),
            &m.report.title,
            17,
            if m.report.error { DANGER } else { GOOD },
        );
        self.fill(Area(224, 152, 560, 330), SURFACE, 12);
        self.document = Some((Area(228, 168, 552, 298), m.report.text.clone()));
        self.button(
            Area(224, 502, 136, 44),
            "复制报告",
            '\u{e8c8}',
            Event::Copy,
            Style::Secondary,
        );
        self.button(
            Area(648, 502, 136, 44),
            "重新检查",
            '\u{e72c}',
            Event::Check,
            Style::Primary,
        );
    }

    fn info(&mut self, about: bool, m: &Model) {
        if about {
            self.title(
                "关于 Codex Theme",
                "独立的第三方外观工具，适用于 Windows Microsoft Store 版 ChatGPT。",
            );
            self.hero(
                "Codex Theme",
                &format!(
                    "版本 {}    ·    Windows {}",
                    release::CURRENT,
                    release::ARCH
                ),
            );
            self.text(Area(224, 269, 560, 26), "运行与隐私", 16, INK);
            self.text(Area(224,306,560,86),"服务通过本机回环调试接口加载主题，不改写官方安装文件。其他本机程序可能访问此端口，请仅在可信电脑使用。个人主题与选择保存在安装目录下的 .local 文件夹中。",14,MUTED);
            self.text(Area(224,407,560,122),format!("安装位置\n{}\n\n许可信息请参阅安装目录中的「第三方许可.txt」及字体目录的 OFL.txt。",m.root.display()),14,MUTED);
        } else {
            self.title(
                "使用帮助",
                "所有主题操作都在 ChatGPT 的「设置 → Codex Theme」中完成。",
            );
            self.fill(Area(224, 108, 560, 438), SURFACE, 12);
            self.document = Some((Area(228, 124, 552, 406), HELP.replace('\n', "\r\n")));
        }
    }

    pub fn build(m: &Model) -> Self {
        let mut v = Self::default();
        v.sidebar(m);
        match m.page {
            Page::Home if m.snapshot.present => v.home(m),
            Page::Home => v.install(m),
            Page::Settings => v.settings(m),
            Page::Diagnostics => v.diagnostics(m),
            Page::Help | Page::About => v.info(m.page == Page::About, m),
            Page::Welcome => v.welcome(),
            Page::Confirm(action) => v.confirm(action),
            Page::Removed => {
                v.buttons.clear();
                v.title("已卸载 Codex Theme", "个人主题和外观设置已保留。");
                v.text(
                    Area(224, 136, 545, 85),
                    "请完全退出 ChatGPT（包括系统托盘）以关闭本次启动的本机调试端口。",
                    16,
                    INK,
                );
                v.button(
                    Area(648, 502, 136, 44),
                    "完成",
                    '\0',
                    Event::Close,
                    Style::Primary,
                );
            }
        }
        if let Some(task) = m.busy {
            let label = match task {
                Event::Check => "正在检查环境…",
                Event::Run(Action::Uninstall) => "正在卸载…",
                Event::Run(Action::Install(_)) => "正在安装并验证…",
                _ => "正在处理，请稍候…",
            };
            v.text(Area(224, 517, 560, 30), label, 14, ACCENT);
            // 保留任务区和设置行的位置，只让底部操作给进度提示留出空间。
            if !m.snapshot.present || m.page == Page::Diagnostics {
                v.buttons
                    .retain(|b| matches!(b.style, Style::Nav | Style::Selected));
            }
        } else if !m.message.is_empty() && m.snapshot.present {
            if m.page == Page::Diagnostics {
                v.text(Area(390, 512, 231, 25), &m.message, 13, ACCENT);
            } else {
                v.fill(Area(220, 508, 571, 60), PAPER, 0);
                v.text(
                    Area(224, 510, 559, 56),
                    &m.message,
                    13,
                    if m.error { DANGER } else { GOOD },
                );
            }
        }
        v
    }
}

pub(super) fn on(value: bool) -> &'static str {
    if value { "已开启" } else { "已关闭" }
}

const HELP: &str = "首次启动\n\n先保存工作并完全退出已打开的 ChatGPT（含系统托盘），再从原版图标启动。看到 Codex Theme 面板表示已连接。首次使用保留官方配色，请点击「全部主题」选用内置主题。\n\n后台运行与诊断\n\n关闭窗口后，服务继续在后台运行，不显示托盘图标。从开始菜单打开 Codex Theme，或重新打开安装包，即可查看状态、运行诊断或停止服务。\n\n切换和导入主题\n\n点击「导入主题」，选择可信的 .cdtheme 文件并核对作者、版本和许可。关闭「主题美化」可恢复官方外观，重新开启会恢复上次配色。「动态任务清单」可独立启停。\n\n检查更新\n\n进入 ChatGPT → 设置 → Codex Theme，点击「检查更新」。未配置发布源时请使用可信的新版完整安装包修复，原安装模式保持不变。\n\n看不到面板\n\n在服务概览启动服务，确认原版联动已开启。完全退出客户端后再用原版图标打开，等主窗口加载后运行诊断。仍有异常时可以复制报告或修复安装。\n\n排查样式问题\n\n尝试在服务设置中启用安全模式，暂时停用个人主题与样式。排查完成后关闭安全模式即可。\n\n命令行与卸载\n\n新开终端运行 codex-theme status 查看状态，codex-theme doctor 检查环境，codex-theme verify 验证窗口。可运行 codex-theme uninstall 卸载。仅服务模式不安装独立管理窗口。";
