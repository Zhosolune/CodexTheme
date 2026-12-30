//! 紧凑的单窗工具面板。逻辑坐标按显示器 DPI 缩放，整行操作使用原生按钮。
use super::{Action, Event, Mode, Model, Page};
use crate::release;
mod help;

pub(super) const WIDTH: i32 = 624;
pub(super) const HEIGHT: i32 = 416;
pub(super) const INK: u32 = 0x1a1a1a;
pub(super) const MUTED: u32 = 0x606060;
pub(super) const ACCENT: u32 = 0x0067c0;
pub(super) const DANGER: u32 = 0xc42b1c;
pub(super) const PAPER: u32 = 0xffffff;
pub(super) const BACKGROUND: u32 = 0xf3f3f3;
pub(super) const OUTLINE: u32 = 0xd6d6d6;
const LINE: u32 = 0xe5e5e5;
pub(super) const GOOD: u32 = 0x0f7b0f;

const MARGIN: i32 = 24;
const CONTENT: i32 = WIDTH - 2 * MARGIN;
const FOOTER: i32 = 348;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area(pub i32, pub i32, pub i32, pub i32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Style {
    Quiet,
    Primary,
    Secondary,
    Destructive,
    Switch(bool),
    Menu,
    Current,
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
            Style::Switch(value) => format!(
                "{}，{}",
                self.caption,
                if value { "已开启" } else { "已关闭" }
            ),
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
    pub thumb: Option<(Area, bool)>,
}

impl Scene {
    fn fill(&mut self, rect: Area, color: u32, radius: i32) {
        self.parts.push(Part::Fill(rect, color, radius));
    }
    fn text(&mut self, rect: Area, text: impl Into<String>, size: i32, color: u32, layout: Layout) {
        self.parts
            .push(Part::Text(rect, text.into(), size, color, layout));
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
    fn title(&mut self, rect: Area, text: &str) {
        self.text(rect, text, 21, INK, Layout::Title);
    }
    fn header(&mut self, title: &str) {
        self.button(
            Area(16, 18, 84, 44),
            "返回",
            '\u{e72b}',
            Event::Go(Page::Home),
            Style::Quiet,
        );
        self.title(Area(116, 18, 292, 44), title);
    }
    fn footer_action(&mut self, label: &str, event: Event, style: Style) {
        self.button(Area(456, FOOTER, 144, 44), label, '\0', event, style);
    }
    fn document(&mut self, top: i32, bottom: i32, text: String) {
        self.fill(Area(MARGIN, top, CONTENT, bottom - top), PAPER, 8);
        self.document = Some((
            Area(MARGIN + 6, top + 16, CONTENT - 12, bottom - top - 32),
            text,
        ));
    }

    // 同一组只画一次背景。按钮覆盖整行，分隔线留在相邻的点击区域之间。
    fn rows(&mut self, top: i32, height: i32, rows: &[(&str, char, Event, Style)]) {
        self.fill(
            Area(MARGIN, top, CONTENT, 16 + height * rows.len() as i32),
            PAPER,
            8,
        );
        for (index, &(caption, glyph, event, style)) in rows.iter().enumerate() {
            let y = top + 8 + height * index as i32;
            if index != 0 {
                self.fill(Area(80, y, 496, 1), LINE, 0);
            }
            self.button(
                Area(32, y + 2, 560, height - 4),
                caption,
                glyph,
                event,
                style,
            );
        }
    }

    fn home(&mut self, m: &Model) {
        let s = &m.snapshot;
        self.parts.push(Part::Logo(Area(36, 34, 36, 36)));
        let status = if m.busy.is_some() {
            "正在处理…"
        } else if !m.message.is_empty() {
            &m.message
        } else if s.status.starts_with("已连接 · 在 ChatGPT 设置") {
            "已连接 ChatGPT"
        } else {
            s.status.trim()
        };
        self.title(
            Area(88, if status.is_empty() { 34 } else { 18 }, 244, 36),
            if s.running {
                "服务运行中"
            } else {
                "服务已停止"
            },
        );
        if let Some(version) = &s.version {
            self.text(
                Area(206, if status.is_empty() { 36 } else { 20 }, 136, 36),
                format!("v{version}"),
                14,
                MUTED,
                Layout::Left,
            );
        }
        if !status.is_empty() {
            let connected = s.running && status.starts_with("已连接");
            self.fill(Area(89, 63, 8, 8), if connected { GOOD } else { MUTED }, 4);
            self.text(Area(105, 57, 256, 42), status, 14, MUTED, Layout::Block);
        }
        if s.running {
            self.button(
                Area(372, 30, 108, 44),
                "重启服务",
                '\0',
                Event::Run(Action::Restart),
                Style::Secondary,
            );
            self.button(
                Area(492, 30, 108, 44),
                "停止服务",
                '\0',
                Event::Go(Page::Confirm(Action::Stop)),
                Style::Secondary,
            );
        } else {
            self.button(
                Area(472, 30, 128, 44),
                "启动服务",
                '\u{e768}',
                Event::Run(Action::Start),
                Style::Primary,
            );
        }

        self.rows(
            104,
            68,
            &[
                (
                    "登录自动启动",
                    '\u{e7e8}',
                    Event::Run(Action::Login(!s.login)),
                    Style::Switch(s.login),
                ),
                (
                    "启动 ChatGPT 时自动连接",
                    '\u{e71b}',
                    if s.linked {
                        Event::Go(Page::Confirm(Action::Link(false)))
                    } else {
                        Event::Run(Action::Link(true))
                    },
                    Style::Switch(s.linked),
                ),
                (
                    "安全模式",
                    '\u{ea18}',
                    Event::Run(Action::Safe(!s.safe)),
                    Style::Switch(s.safe),
                ),
            ],
        );
        for (i, (caption, glyph, page)) in [
            ("运行诊断", '\u{e9d9}', Page::Diagnostics),
            ("程序维护", '\u{e90f}', Page::Maintenance),
            ("使用帮助", '\u{e897}', Page::Help),
            ("关于软件", '\u{e946}', Page::About),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                Area(MARGIN + i as i32 * 144, FOOTER, 144, 44),
                caption,
                glyph,
                Event::Go(page),
                Style::Quiet,
            );
        }
    }

    fn maintenance(&mut self, m: &Model) {
        let s = &m.snapshot;
        self.header("程序维护");
        let mode = match s.mode {
            Some(Mode::Full) => "完整安装",
            Some(Mode::ServiceOnly) => "仅服务",
            None => "旧版安装",
        };
        let installed = s
            .version
            .as_ref()
            .map_or_else(|| mode.to_string(), |v| format!("{mode}  v{v}"));
        self.text(Area(352, 18, 242, 44), installed, 13, MUTED, Layout::Right);
        let mut rows = vec![(
            if upgrade(m) {
                "安装此版本"
            } else {
                "修复安装"
            },
            '\u{e90f}',
            Event::Go(Page::Confirm(Action::Repair)),
            Style::Menu,
        )];
        if s.backup {
            rows.push((
                "回退上一版",
                '\u{e7a7}',
                Event::Go(Page::Confirm(Action::Rollback)),
                Style::Menu,
            ));
        }
        if m.payload.is_some()
            && let Some(mode) = s.mode
        {
            let (label, target) = match mode {
                Mode::Full => ("切换为仅服务模式", Mode::ServiceOnly),
                Mode::ServiceOnly => ("添加图形管理界面", Mode::Full),
            };
            rows.push((
                label,
                '\u{e8a7}',
                Event::Go(Page::Confirm(Action::Install(Some(target)))),
                Style::Menu,
            ));
        }
        rows.push((
            "卸载程序",
            '\u{e74d}',
            Event::Go(Page::Confirm(Action::Uninstall)),
            Style::Menu,
        ));
        self.rows(80, 64, &rows);
        if m.payload.is_some() && s.version.as_deref() != Some(release::CURRENT) {
            let version = release::CURRENT;
            self.text(
                Area(32, 356, 560, 30),
                format!("安装包版本  v{version}"),
                13,
                MUTED,
                Layout::Left,
            );
        }
    }

    fn install(&mut self, m: &Model) {
        self.parts.push(Part::Logo(Area(32, 30, 36, 36)));
        self.title(Area(84, 26, 320, 44), "安装 Codex Theme");
        self.text(
            Area(408, 26, 184, 44),
            format!("v{}", release::CURRENT),
            14,
            MUTED,
            Layout::Right,
        );
        self.fill(Area(MARGIN, 92, CONTENT, 138), PAPER, 8);
        self.text(Area(44, 104, 88, 34), "安装位置", 14, MUTED, Layout::Left);
        self.text(
            Area(140, 111, 440, 46),
            m.root.display().to_string(),
            14,
            INK,
            Layout::Block,
        );
        self.fill(Area(44, 162, 536, 1), LINE, 0);
        self.text(Area(44, 174, 88, 44), "ChatGPT", 14, MUTED, Layout::Left);
        self.text(
            Area(140, 174, 440, 44),
            &m.report.title,
            14,
            if m.report.error { DANGER } else { INK },
            Layout::Left,
        );
        self.text(
            Area(32, 250, 560, 82),
            "添加开始菜单入口和用户 PATH，登录时启动服务。\n默认开启自动连接，可能在窗口显示前重开一次 ChatGPT，并开放本机调试端口。\n其他本机程序可访问此端口，请仅在可信电脑安装。",
            14, MUTED, Layout::Block,
        );
        self.button(
            Area(16, FOOTER, 120, 44),
            "环境检查",
            '\u{e9d9}',
            Event::Go(Page::Diagnostics),
            Style::Quiet,
        );
        self.button(
            Area(142, FOOTER, 116, 44),
            "使用帮助",
            '\u{e897}',
            Event::Go(Page::Help),
            Style::Quiet,
        );
        self.button(
            Area(264, FOOTER, 116, 44),
            "关于软件",
            '\u{e946}',
            Event::Go(Page::About),
            Style::Quiet,
        );
        self.footer_action(
            "立即安装",
            Event::Run(Action::Install(Some(Mode::Full))),
            Style::Primary,
        );
    }

    fn welcome(&mut self) {
        self.parts.push(Part::Logo(Area(32, 30, 36, 36)));
        self.title(Area(84, 26, 420, 44), "安装成功");
        self.fill(Area(MARGIN, 94, CONTENT, 212), PAPER, 8);
        for (index, line) in [
            "保存工作，完全退出 ChatGPT（含系统托盘）。",
            "重新打开 ChatGPT。",
            "进入「设置 → Codex Theme → 全部主题」选择配色。",
        ]
        .into_iter()
        .enumerate()
        {
            let y = 114 + index as i32 * 60;
            self.text(
                Area(40, y, 36, 44),
                (index + 1).to_string(),
                16,
                ACCENT,
                Layout::Center,
            );
            self.text(Area(88, y, 488, 44), line, 15, INK, Layout::Left);
        }
        self.button(
            Area(24, FOOTER, 120, 44),
            "检查连接",
            '\u{e9d9}',
            Event::Go(Page::Diagnostics),
            Style::Quiet,
        );
        self.footer_action("完成", Event::Close, Style::Primary);
    }

    fn confirm(&mut self, action: Action, m: &Model) {
        use Action::*;
        let (title, detail, yes) = match action {
            Stop => (
                "停止服务？",
                "已连接的窗口将恢复官方外观。登录启动设置保持不变。",
                "停止服务",
            ),
            Link(false) => (
                "关闭自动连接？",
                "下次启动 ChatGPT 时不再自动加载主题。完全退出 ChatGPT 后，本次调试端口才会关闭。",
                "关闭自动连接",
            ),
            Uninstall => (
                "卸载 Codex Theme？",
                "将停止服务并移除程序和系统入口，保留个人主题与设置。完全退出 ChatGPT 后，本次调试端口才会关闭。",
                "确认卸载",
            ),
            Repair if upgrade(m) => (
                "安装此版本？",
                "将替换程序文件并重启服务，保留安装模式和个人设置。",
                "安装此版本",
            ),
            Repair => (
                "修复安装？",
                "将恢复程序文件并重启服务，保留安装模式和个人设置。",
                "修复安装",
            ),
            Rollback => (
                "回退上一版？",
                "将恢复上次备份的程序并消耗备份。个人数据保留，管理界面可能随版本回退而移除。",
                "确认回退",
            ),
            Install(Some(Mode::Full)) => (
                "添加图形管理界面？",
                "将添加管理程序和开始菜单入口并重启服务，保留个人设置。",
                "安装完整版",
            ),
            Install(Some(Mode::ServiceOnly)) => (
                "切换为仅服务模式？",
                "将移除管理界面和开始菜单入口，保留主题服务和命令行工具。",
                "切换模式",
            ),
            _ => unreachable!("此操作不使用确认页"),
        };
        self.title(Area(40, 108, 544, 44), title);
        self.text(Area(40, 164, 544, 116), detail, 16, MUTED, Layout::Block);
        self.button(
            Area(332, FOOTER, 112, 44),
            "取消",
            '\0',
            Event::Go(m.page.back()),
            Style::Secondary,
        );
        self.footer_action(
            yes,
            Event::Run(action),
            if matches!(action, Uninstall | Stop) {
                Style::Destructive
            } else {
                Style::Primary
            },
        );
    }

    fn diagnostics(&mut self, m: &Model) {
        self.header(if m.snapshot.present {
            "运行诊断"
        } else {
            "环境检查"
        });
        if m.busy.is_some() {
            return;
        }
        if m.snapshot.present {
            if m.record < m.report.older.len() {
                self.button(
                    Area(332, 18, 92, 44),
                    "上一份",
                    '\u{e76b}',
                    Event::Record(m.record + 1),
                    Style::Quiet,
                );
            }
            let count = m.report.older.len() + 1;
            self.text(
                Area(424, 18, 84, 44),
                format!("{} / {count}", count - m.record),
                14,
                MUTED,
                Layout::Center,
            );
            if m.record > 0 {
                self.button(
                    Area(508, 18, 92, 44),
                    "下一份",
                    '\u{e76c}',
                    Event::Record(m.record - 1),
                    Style::Quiet,
                );
            }
            self.document(80, 328, m.report.at(m.record).into());
        } else if m.report.error {
            self.text(
                Area(32, 76, 560, 32),
                &m.report.title,
                16,
                DANGER,
                Layout::Left,
            );
            self.document(120, 328, m.report.text.clone());
        } else {
            self.document(80, 328, m.report.text.clone());
        }
        self.button(
            Area(24, FOOTER, 124, 44),
            "复制报告",
            '\u{e8c8}',
            Event::Copy,
            Style::Quiet,
        );
        self.text(
            Area(160, FOOTER, 280, 44),
            match (m.report.unsaved, m.message.is_empty()) {
                (true, true) => "未能保存本次记录",
                (true, false) => "已复制，未能保存本次记录",
                _ => &m.message,
            },
            13,
            if m.report.unsaved { DANGER } else { GOOD },
            Layout::Left,
        );
        self.footer_action("重新检查", Event::Check, Style::Secondary);
    }

    fn about(&mut self, m: &Model) {
        self.header("关于软件");
        if m.checking.is_none() {
            self.button(
                Area(476, 18, 124, 44),
                "检查更新",
                '\u{e72c}',
                Event::Latest,
                Style::Secondary,
            );
        }
        self.parts.push(Part::Logo(Area(32, 82, 32, 32)));
        self.text(Area(76, 76, 240, 44), "Codex Theme", 18, INK, Layout::Left);
        self.text(
            Area(344, 76, 248, 44),
            format!("Windows {}", release::ARCH),
            14,
            MUTED,
            Layout::Right,
        );
        self.fill(Area(MARGIN, 132, CONTENT, 156), PAPER, 8);
        let installed = m.snapshot.version.as_deref();
        let latest = if m.checking.is_some() {
            "正在查询 GitHub…".into()
        } else {
            match &m.latest {
                None => "尚未检查".into(),
                Some(Err(reason)) => reason.clone(),
                Some(Ok(v)) => {
                    let hint = match installed.and_then(release::version) {
                        Some(local) if Some(local) < release::version(v) => "   ·   有新版本",
                        Some(local) if Some(local) > release::version(v) => "   ·   本机版本较新",
                        Some(_) => "   ·   已是最新",
                        None => "",
                    };
                    format!("v{v}{hint}")
                }
            }
        };
        let local = match installed {
            Some(v) => format!("v{v}"),
            None if m.snapshot.present => "版本未知".into(),
            None => "未安装".into(),
        };
        for (i, (name, value)) in [
            ("已安装服务", local),
            (
                if m.payload.is_some() {
                    "当前安装包"
                } else {
                    "当前管理器"
                },
                format!("v{}", release::CURRENT),
            ),
            ("最新正式版", latest),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 132 + i as i32 * 52;
            if i > 0 {
                self.fill(Area(44, y, 536, 1), LINE, 0);
            }
            self.text(Area(44, y, 108, 52), name, 14, MUTED, Layout::Left);
            let failed = i == 2 && m.checking.is_none() && matches!(m.latest, Some(Err(_)));
            self.text(
                Area(150, y, 430, 52),
                value,
                if failed { 14 } else { 15 },
                if failed { DANGER } else { INK },
                Layout::Right,
            );
        }
        self.text(Area(32, 306, 80, 24), "安装位置", 14, MUTED, Layout::Left);
        self.text(
            Area(116, 308, 476, 48),
            m.root.display().to_string(),
            14,
            INK,
            Layout::Block,
        );
        self.text(
            Area(32, 356, 560, 36),
            "许可文件   第三方许可.txt   /   assets\\fonts\\OFL.txt",
            13,
            MUTED,
            Layout::Left,
        );
    }

    pub fn build(m: &Model) -> Self {
        let mut v = Self::default();
        if m.error && !m.message.is_empty() {
            v.title(Area(32, 24, 560, 44), "操作未完成");
            v.document(88, 328, m.message.clone());
            v.footer_action("返回", Event::Go(m.page), Style::Secondary);
            return v;
        }
        match m.page {
            Page::Home if m.snapshot.present => v.home(m),
            Page::Home => v.install(m),
            Page::Maintenance => v.maintenance(m),
            Page::Diagnostics => v.diagnostics(m),
            Page::Help => v.help(m.topic),
            Page::About => v.about(m),
            Page::Welcome => v.welcome(),
            Page::Confirm(action) => v.confirm(action, m),
            Page::Removed => {
                v.title(Area(40, 76, 544, 44), "已卸载 Codex Theme");
                v.text(
                    Area(40, 144, 544, 110),
                    "个人主题和设置已保留。请完全退出 ChatGPT 以关闭调试端口。",
                    16,
                    MUTED,
                    Layout::Block,
                );
                v.footer_action("完成", Event::Close, Style::Primary);
            }
        }
        if let Some(task) = m.busy
            && !(m.page == Page::Home && m.snapshot.present)
        {
            let label = match task {
                Event::Check => "正在检查环境…",
                Event::Run(Action::Uninstall) => "正在卸载…",
                Event::Run(Action::Install(_)) => "正在安装并验证…",
                _ => "正在处理…",
            };
            v.buttons.retain(|b| b.rect.1 < FOOTER);
            v.text(
                Area(MARGIN, FOOTER, CONTENT, 44),
                label,
                14,
                MUTED,
                Layout::Center,
            );
        }
        v
    }
}

fn upgrade(m: &Model) -> bool {
    m.payload.is_some()
        && m.snapshot.version.as_deref().and_then(release::version)
            < release::version(release::CURRENT)
}
