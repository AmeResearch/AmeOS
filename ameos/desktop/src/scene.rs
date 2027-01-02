// SPDX-License-Identifier: BSD-2-Clause
pub use crate::theme::Theme;
use crate::theme::ThemePalette;
use crate::{
    apps::{self, DesktopApp},
    config,
    lock::{IdleState, LockScreen},
    notifications::{close_button_rect, toast_rect, NotificationCenter, Urgency},
    status::{format_uptime, StatusPoller, SystemStatus},
};
use ame_gfx::{Canvas, Color, Rect};
use fontdue::{Font, FontSettings};
use std::{
    error::Error,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const IDLE_TERM_NOTICE: &str = "do you listening to Teto's music?";

const SPOOL_POLL_INTERVAL: Duration = Duration::from_secs(1);
const STATUS_POLL_INTERVAL: Duration = Duration::from_secs(10);

pub fn pixel_count(width: u32, height: u32) -> Result<usize, &'static str> {
    width
        .checked_mul(height)
        .filter(|&size| (1..=16_777_216).contains(&size))
        .map(|size| size as usize)
        .ok_or("unsupported frame dimensions")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Suspend,
    Reboot,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Theme(Theme),
    Launcher,
    Terminal,
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    TestNotification,
    ToggleDnd,
    Lock,
    ControlCenter,
    VolumeDown,
    VolumeUp,
    ToggleMute,
    BrightnessDown,
    BrightnessUp,
    Slider(Slider),
    Search,
    LaunchApp(usize),
    PowerMenu,
    SessionLogout,
    SystemPower(PowerAction),
    PopupSurface,
    DismissNotification(u64),
    UnlockButton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Volume,
    Brightness,
}

#[derive(Clone, Copy)]
pub struct Layout {
    scale: f64,
    width: i32,
    height: i32,
}

impl Layout {
    pub fn new(width: u32, height: u32) -> Self {
        let scale = (f64::from(width) / 1100.0).min(f64::from(height) / 700.0);
        Self::scaled(width, height, scale)
    }

    pub fn for_design(width: u32, height: u32, design: Design) -> Self {
        if design == Design::Floating {
            return Self::new(width, height);
        }
        let scale = (f64::from(width) / 1100.0)
            .min(f64::from(height) / 700.0)
            .max(1.0)
            .min(f64::from(width) / 672.0)
            .min(f64::from(height) / 528.0);
        Self::scaled(width, height, scale)
    }

    fn scaled(width: u32, height: u32, scale: f64) -> Self {
        Self {
            scale,
            width: (f64::from(width) / scale) as i32,
            height: (f64::from(height) / scale) as i32,
        }
    }

    fn pixel(self, value: i32) -> i32 {
        (f64::from(value) * self.scale).round() as i32
    }

    fn rect(self, rect: Rect) -> Rect {
        let x = self.pixel(rect.x);
        let y = self.pixel(rect.y);
        Rect::new(
            x,
            y,
            (self.pixel(rect.x + rect.width as i32) - x) as u32,
            (self.pixel(rect.y + rect.height as i32) - y) as u32,
        )
    }

    fn power_button(self) -> Rect {
        Rect::new(self.width - 53, 15, 32, 28)
    }

    fn lock_button(self) -> Rect {
        Rect::new(self.width - 91, 15, 32, 28)
    }

    fn dnd_button(self) -> Rect {
        Rect::new(self.width - 177, 15, 80, 28)
    }

    fn status_button(self) -> Rect {
        Rect::new(self.width - 349, 15, 166, 28)
    }

    fn left_island(self) -> Rect {
        Rect::new(14, 10, 342, 38)
    }

    fn center_island(self) -> Rect {
        Rect::new(self.width / 2 - 138, 10, 276, 38)
    }

    fn right_island(self) -> Rect {
        Rect::new(self.width - 356, 10, 342, 38)
    }

    fn clock_pill(self) -> Rect {
        let c = self.center_island();
        Rect::new(c.x + 150, c.y + 5, 118, 28)
    }

    fn theme_button(self, index: usize) -> Rect {
        let (dx, w) = match index {
            0 => (54, 106),
            1 => (164, 88),
            _ => (256, 78),
        };
        Rect::new(14 + dx, 15, w, 28)
    }

    fn power_menu(self) -> Rect {
        Rect::new(self.width - 246, 58, 232, 266)
    }

    fn power_menu_item(self, index: i32) -> Rect {
        let r = self.power_menu();
        Rect::new(r.x + 10, r.y + 42 + index * 43, r.width - 20, 38)
    }

    fn control_center(self) -> Rect {
        Rect::new(self.width - 356, 58, 342, 376)
    }

    fn cc_audio_card(self) -> Rect {
        let r = self.control_center();
        Rect::new(r.x + 12, r.y + 44, r.width - 24, 78)
    }

    fn cc_vol_down(self) -> Rect {
        let c = self.cc_audio_card();
        Rect::new(c.x + 12, c.y + 46, 88, 24)
    }

    fn cc_vol_mute(self) -> Rect {
        let c = self.cc_audio_card();
        Rect::new(c.x + 108, c.y + 46, 102, 24)
    }

    fn cc_vol_up(self) -> Rect {
        let c = self.cc_audio_card();
        Rect::new(c.x + 218, c.y + 46, 88, 24)
    }

    fn cc_brightness_card(self) -> Rect {
        let r = self.control_center();
        Rect::new(r.x + 12, r.y + 130, r.width - 24, 76)
    }

    fn cc_bright_down(self) -> Rect {
        let c = self.cc_brightness_card();
        Rect::new(c.x + 12, c.y + 44, 143, 24)
    }

    fn cc_bright_up(self) -> Rect {
        let c = self.cc_brightness_card();
        Rect::new(c.x + 163, c.y + 44, 143, 24)
    }

    fn cc_system_card(self) -> Rect {
        let r = self.control_center();
        Rect::new(r.x + 12, r.y + 214, r.width - 24, 102)
    }

    fn cc_dnd_button(self) -> Rect {
        let r = self.control_center();
        Rect::new(r.x + 12, r.y + 326, 154, 36)
    }

    fn cc_terminal_button(self) -> Rect {
        let r = self.control_center();
        Rect::new(r.x + 176, r.y + 326, 154, 36)
    }

    fn dock_button(self, index: i32) -> Rect {
        Rect::new(
            self.width / 2 - 170 + index * 174,
            self.height - 62,
            166,
            42,
        )
    }

    // ── Capsule chrome geometry (shared by drawing and hit-testing) ─────

    fn capsule_bar(self) -> Rect {
        let bar_w = 640.min((self.width - 28).max(0));
        Rect::new((self.width - bar_w) / 2, self.height - 76, bar_w as u32, 58)
    }

    fn capsule_button(self, kind: i32) -> Rect {
        let bar = self.capsule_bar();
        let x = bar.x + bar.width as i32 - 16 - 154 + kind * 40;
        Rect::new(x, bar.y + 12, 34, 34)
    }

    fn capsule_status_rect(self) -> Rect {
        let bar = self.capsule_bar();
        Rect::new(bar.x + 154, bar.y + 12, 188, 34)
    }

    fn capsule_bell_rect(self) -> Rect {
        let bar = self.capsule_bar();
        Rect::new(bar.x + 354, bar.y + 12, 104, 34)
    }

    fn capsule_max_rows(self) -> usize {
        let bar = self.capsule_bar();
        // Keep room for the first notification even on the smallest desktop.
        ((bar.y - 56 - 92) / 52).clamp(4, 10) as usize
    }

    /// Returns (surface, first row y, divider y) in logical coordinates.
    fn capsule_panel(self, rows: usize) -> (Rect, i32, i32) {
        let bar = self.capsule_bar();
        let rows_area = (rows.max(1) as i32) * 52 - 8;
        let divider_y = bar.y - 2;
        let first_row_y = divider_y - 16 - rows_area;
        let panel_y = first_row_y - 46;
        (
            Rect::new(bar.x, panel_y, bar.width, (bar.y + 58 - panel_y) as u32),
            first_row_y,
            divider_y,
        )
    }

    fn capsule_row(self, rows: usize, index: i32) -> Rect {
        let bar = self.capsule_bar();
        let (_, first_row_y, _) = self.capsule_panel(rows);
        Rect::new(bar.x + 12, first_row_y + index * 52, bar.width - 24, 44)
    }

    fn search_field(self, rows: usize) -> Rect {
        let (panel, _, _) = self.capsule_panel(rows);
        Rect::new(panel.x + 290, panel.y + 9, panel.width - 306, 30)
    }

    fn slider_track(self, slider: Slider) -> Rect {
        let row = self.capsule_row(5, if slider == Slider::Volume { 0 } else { 1 });
        Rect::new(row.x + 158, row.y + 7, row.width - 270, 30)
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn slider_value(self, slider: Slider, x: f64) -> u8 {
        let r = self.rect(self.slider_track(slider));
        let value = (100.0 * (x - f64::from(r.x)) / f64::from(r.width.max(1))).round() as u8;
        value.clamp(if slider == Slider::Brightness { 5 } else { 0 }, 100)
    }

    fn mute_button(self) -> Rect {
        let row = self.capsule_row(5, 0);
        Rect::new(row.x + 6, row.y + 6, 84, 32)
    }

    fn capsule_row_minus(self, row: Rect) -> Rect {
        Rect::new(row.x + row.width as i32 - 96, row.y + 8, 40, 28)
    }

    fn capsule_row_plus(self, row: Rect) -> Rect {
        Rect::new(row.x + row.width as i32 - 48, row.y + 8, 40, 28)
    }

    fn capsule_theme_chip(self, row: Rect, index: i32) -> Rect {
        let chip_w = (row.width as i32 - 16) / 3;
        Rect::new(
            row.x + 8 + index * (chip_w + 8),
            row.y + 5,
            (chip_w - 8).max(0) as u32,
            34,
        )
    }

    fn launcher(self, app_count: usize) -> Rect {
        let extra = if app_count > 0 {
            28 + app_count as i32 * 40
        } else {
            0
        };
        let height = 204 + extra;
        let y = (self.height - 82 - height).max(58);
        Rect::new(self.width / 2 - 180, y, 360, height as u32)
    }

    fn launcher_item(self, app_count: usize, index: i32) -> Rect {
        let r = self.launcher(app_count);
        Rect::new(r.x + 12, r.y + 46 + index * 49, r.width - 24, 42)
    }

    fn launcher_app_item(self, app_count: usize, index: usize) -> Rect {
        let r = self.launcher(app_count);
        Rect::new(r.x + 12, r.y + 220 + index as i32 * 40, r.width - 24, 34)
    }

    fn lock_card(self, shift: (i32, i32)) -> Rect {
        Rect::new(
            self.width / 2 - 190 + shift.0,
            self.height / 2 - 135 + shift.1,
            380,
            270,
        )
    }

    fn unlock_button(self, shift: (i32, i32)) -> Rect {
        let card = self.lock_card(shift);
        Rect::new(card.x + 90, card.y + 206, 200, 42)
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn hit(self, x: f64, y: f64, scene: &Scene, now: Instant) -> Option<Action> {
        let px = x.floor() as i32;
        let py = y.floor() as i32;

        // While locked, block every desktop surface and only allow the Unlock button
        // (and nothing at all while the OLED blackout screen is displayed).
        if scene.lock.is_locked() {
            if scene.lock.idle_state(scene.theme, now) == IdleState::OledBlanked {
                return None;
            }
            let shift = scene.lock.oled_shift(scene.theme, now);
            return self
                .rect(self.unlock_button(shift))
                .contains(px, py)
                .then_some(Action::UnlockButton);
        }

        if scene.design == Design::Capsule {
            return self.hit_capsule(px, py, scene, now);
        }

        // Control Center dropdown is painted above the power menu, notifications,
        // and desktop chrome, so hit-testing checks it first to match visual z-order.
        if scene.control_center && self.rect(self.control_center()).contains(px, py) {
            for (rect, action) in [
                (self.cc_vol_down(), Action::VolumeDown),
                (self.cc_vol_mute(), Action::ToggleMute),
                (self.cc_vol_up(), Action::VolumeUp),
                (self.cc_bright_down(), Action::BrightnessDown),
                (self.cc_bright_up(), Action::BrightnessUp),
                (self.cc_dnd_button(), Action::ToggleDnd),
                (self.cc_terminal_button(), Action::Terminal),
            ] {
                if self.rect(rect).contains(px, py) {
                    return Some(action);
                }
            }
            return Some(Action::PopupSurface);
        }

        // Power & session dropdown sits above notifications and desktop chrome.
        // Consume every hit inside its bounding rectangle so clicks on the
        // header, padding, or row gaps never dismiss a toast underneath.
        if scene.power_menu && self.rect(self.power_menu()).contains(px, py) {
            for (idx, action) in [
                (0, Action::Lock),
                (1, Action::SessionLogout),
                (2, Action::SystemPower(PowerAction::Suspend)),
                (3, Action::SystemPower(PowerAction::Reboot)),
                (4, Action::SystemPower(PowerAction::Shutdown)),
            ] {
                if self.rect(self.power_menu_item(idx)).contains(px, py) {
                    return Some(action);
                }
            }
            return Some(Action::PopupSurface);
        }

        // Notification toasts sit above desktop chrome (clicking close or card dismisses).
        for (index, notif) in scene.notifications.visible().into_iter().enumerate() {
            let toast = toast_rect(self.width, index);
            if self.rect(toast).contains(px, py) {
                return Some(Action::DismissNotification(notif.id));
            }
        }

        if self.rect(self.power_button()).contains(px, py) {
            return Some(Action::PowerMenu);
        }
        if self.rect(self.lock_button()).contains(px, py) {
            return Some(Action::Lock);
        }
        if self.rect(self.dnd_button()).contains(px, py) {
            return Some(Action::ToggleDnd);
        }
        if self.rect(self.status_button()).contains(px, py) {
            return Some(Action::ControlCenter);
        }
        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            if self.rect(self.theme_button(index)).contains(px, py) {
                return Some(Action::Theme(theme));
            }
        }
        let app_count = scene.apps.len().min(4);
        if scene.launcher && self.rect(self.launcher(app_count)).contains(px, py) {
            if self.rect(self.launcher_item(app_count, 0)).contains(px, py) {
                return Some(Action::Terminal);
            }
            if self.rect(self.launcher_item(app_count, 1)).contains(px, py) {
                return Some(Action::ControlCenter);
            }
            if self.rect(self.launcher_item(app_count, 2)).contains(px, py) {
                return Some(Action::Lock);
            }
            for idx in 0..app_count {
                if self
                    .rect(self.launcher_app_item(app_count, idx))
                    .contains(px, py)
                {
                    return Some(Action::LaunchApp(idx));
                }
            }
            return Some(Action::PopupSurface);
        }
        if self.rect(self.dock_button(0)).contains(px, py) {
            Some(Action::Launcher)
        } else if self.rect(self.dock_button(1)).contains(px, py) {
            Some(Action::Terminal)
        } else {
            None
        }
    }

    fn hit_capsule(self, px: i32, py: i32, scene: &Scene, now: Instant) -> Option<Action> {
        for (index, notif) in scene.notifications.visible().into_iter().enumerate() {
            if self.rect(scene.toast(self, index)).contains(px, py) {
                return Some(Action::DismissNotification(notif.id));
            }
        }
        if let Some((kind, rows)) = scene.capsule_panel_state(self) {
            let (panel, _, _) = self.capsule_panel(rows);
            if self.rect(panel).contains(px, py) && !self.rect(self.capsule_bar()).contains(px, py)
            {
                if scene.open_progress(now) < 1.0 {
                    return Some(Action::PopupSurface);
                }
                if kind == CapsuleKind::Launcher
                    && self.rect(self.search_field(rows)).contains(px, py)
                {
                    return Some(Action::Search);
                }
                for idx in 0..rows {
                    let row = self.capsule_row(rows, idx as i32);
                    if !self.rect(row).contains(px, py) {
                        continue;
                    }
                    return Some(match kind {
                        CapsuleKind::Control => match idx {
                            0 => {
                                if self.rect(self.capsule_row_plus(row)).contains(px, py) {
                                    Action::VolumeUp
                                } else if self.rect(self.capsule_row_minus(row)).contains(px, py) {
                                    Action::VolumeDown
                                } else if self.rect(self.mute_button()).contains(px, py) {
                                    Action::ToggleMute
                                } else if self
                                    .rect(self.slider_track(Slider::Volume))
                                    .contains(px, py)
                                {
                                    Action::Slider(Slider::Volume)
                                } else {
                                    Action::PopupSurface
                                }
                            }
                            1 => {
                                if self.rect(self.capsule_row_plus(row)).contains(px, py) {
                                    Action::BrightnessUp
                                } else if self.rect(self.capsule_row_minus(row)).contains(px, py) {
                                    Action::BrightnessDown
                                } else if self
                                    .rect(self.slider_track(Slider::Brightness))
                                    .contains(px, py)
                                {
                                    Action::Slider(Slider::Brightness)
                                } else {
                                    Action::PopupSurface
                                }
                            }
                            3 => Action::ToggleDnd,
                            4 => Theme::ALL
                                .into_iter()
                                .enumerate()
                                .find_map(|(i, theme)| {
                                    self.rect(self.capsule_theme_chip(row, i as i32))
                                        .contains(px, py)
                                        .then_some(Action::Theme(theme))
                                })
                                .unwrap_or(Action::PopupSurface),
                            _ => Action::PopupSurface,
                        },
                        CapsuleKind::Launcher | CapsuleKind::Power => scene
                            .capsule_row_action(self, kind, idx)
                            .unwrap_or(Action::PopupSurface),
                    });
                }
                return Some(Action::PopupSurface);
            }
        }

        for (kind, action) in [
            (0, Action::Launcher),
            (1, Action::Terminal),
            (2, Action::Lock),
            (3, Action::PowerMenu),
        ] {
            if self.rect(self.capsule_button(kind)).contains(px, py) {
                return Some(action);
            }
        }
        if self.rect(self.capsule_status_rect()).contains(px, py) {
            return Some(Action::ControlCenter);
        }
        if self.rect(self.capsule_bell_rect()).contains(px, py) {
            return Some(Action::ToggleDnd);
        }
        if self.rect(self.capsule_bar()).contains(px, py) {
            return Some(Action::PopupSurface);
        }
        None
    }
}

/// `Floating` retains the original three-island layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Design {
    Floating,
    Capsule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CapsuleKind {
    Launcher,
    Control,
    Power,
}

pub struct Scene {
    pub theme: Theme,
    pub design: Design,
    pub launcher: bool,
    pub power_menu: bool,
    pub control_center: bool,
    pub pending_power: Option<PowerAction>,
    pub notifications: NotificationCenter,
    pub lock: LockScreen,
    pub status: StatusPoller,
    pub apps: Vec<DesktopApp>,
    pub search: Option<String>,
    pub app_offset: usize,
    pub app_selection: Option<usize>,
    pub drag: Option<(Slider, u8)>,
    pub opened_at: Option<Instant>,
    hover_state: (Option<Action>, Instant),
    pub open_terminals: Arc<AtomicUsize>,
    idle_term_notified: bool,
    spool_path: Option<PathBuf>,
    spool_dir: Option<PathBuf>,
    theme_file: Option<PathBuf>,
    last_theme_file_value: Option<Theme>,
    last_spool_poll: Instant,
    last_minute_bucket: u64,
    last_oled_shift: (i32, i32),
    font: Font,
    background: Vec<u32>,
    background_key: Option<(u32, u32, Theme)>,
}

impl Scene {
    pub fn new(theme: Theme) -> Result<Self, Box<dyn Error>> {
        let now = Instant::now();
        let lock = LockScreen::new(now)?;
        let font = Font::from_bytes(load_font()?, FontSettings::default())?;
        // Capsule is the default chrome; floating islands remain available
        // for comparison/rollback via AMEDE_DESIGN=floating.
        let design = match std::env::var("AMEDE_DESIGN") {
            Ok(v) if v.eq_ignore_ascii_case("floating") => Design::Floating,
            _ => Design::Capsule,
        };
        Ok(Self {
            theme,
            design,
            launcher: false,
            power_menu: false,
            control_center: false,
            pending_power: None,
            notifications: NotificationCenter::new(),
            lock,
            // Start empty and let background StatusPoller fill readings without
            // blocking startup or the window event loop.
            status: StatusPoller::new(SystemStatus::empty()),
            apps: apps::discover_apps(),
            search: None,
            app_offset: 0,
            app_selection: None,
            drag: None,
            opened_at: None,
            hover_state: (None, now),
            open_terminals: Arc::new(AtomicUsize::new(0)),
            idle_term_notified: false,
            spool_path: NotificationCenter::default_spool_path(),
            spool_dir: NotificationCenter::default_spool_dir(),
            theme_file: config::theme_file_path(),
            last_theme_file_value: config::theme_file_path()
                .as_deref()
                .and_then(config::load_theme_from_file),
            last_spool_poll: now,
            last_minute_bucket: current_minute_bucket(),
            last_oled_shift: (0, 0),
            font,
            background: Vec::new(),
            background_key: None,
        })
    }

    #[cfg(test)]
    fn with_lock(theme: Theme, lock: LockScreen, now: Instant) -> Result<Self, Box<dyn Error>> {
        let font = Font::from_bytes(load_font()?, FontSettings::default())?;
        Ok(Self {
            theme,
            design: Design::Floating,
            launcher: false,
            power_menu: false,
            control_center: false,
            pending_power: None,
            notifications: NotificationCenter::new(),
            lock,
            status: StatusPoller::new(SystemStatus::empty()),
            apps: Vec::new(),
            search: None,
            app_offset: 0,
            app_selection: None,
            drag: None,
            opened_at: None,
            hover_state: (None, now),
            open_terminals: Arc::new(AtomicUsize::new(0)),
            idle_term_notified: false,
            spool_path: None,
            spool_dir: None,
            theme_file: None,
            last_theme_file_value: None,
            last_spool_poll: now,
            last_minute_bucket: current_minute_bucket(),
            last_oled_shift: (0, 0),
            font,
            background: Vec::new(),
            background_key: None,
        })
    }

    pub fn close_popups(&mut self) {
        self.search = None;
        self.app_offset = 0;
        self.app_selection = None;
        self.drag = None;
        self.opened_at = None;
        self.launcher = false;
        self.power_menu = false;
        self.control_center = false;
        self.pending_power = None;
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn record_synced_theme(&mut self, theme: Theme) {
        self.last_theme_file_value = Some(theme);
    }

    pub fn notify(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        urgency: Urgency,
        now: Instant,
    ) -> u64 {
        self.notifications.push(title, body, urgency, now)
    }

    /// Engage auto-lock immediately if the inactivity timeout has already
    /// elapsed before processing new input.
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn check_overdue_lock(&mut self, now: Instant) -> bool {
        if self.lock.check_overdue_lock(now) {
            self.close_popups();
            return true;
        }
        false
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn record_activity(&mut self, now: Instant) -> bool {
        self.idle_term_notified = false;
        self.lock.record_activity(self.theme, now)
    }

    fn has_open_terminal(&self) -> bool {
        let tracked = self.open_terminals.load(Ordering::Relaxed) > 0;
        #[cfg(target_os = "freebsd")]
        {
            tracked
                || std::process::Command::new("pgrep")
                    .args(["-x", "foot"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
        }
        #[cfg(not(target_os = "freebsd"))]
        {
            tracked
        }
    }

    /// Advance timers (notification expiry, external spool intake, idle
    /// auto-lock, dimming, OLED blanking, pixel shift, lock-screen clock).
    /// Returns `true` when the visual scene changed and needs a redraw.
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn tick(&mut self, now: Instant) -> bool {
        let mut notif_changed = self.notifications.prune_expired(now);
        let mut external_theme_changed = false;

        if now.saturating_duration_since(self.last_spool_poll) >= SPOOL_POLL_INTERVAL {
            self.last_spool_poll = now;
            if let Some(path) = &self.spool_path {
                if self.notifications.poll_spool_file(path, now) > 0 {
                    notif_changed = true;
                }
            }
            if let Some(dir) = &self.spool_dir {
                if self.notifications.poll_spool_dir(dir, now) > 0 {
                    notif_changed = true;
                }
            }
            if let Some(path) = &self.theme_file {
                if let Some(disk_theme) = config::load_theme_from_file(path) {
                    if self.last_theme_file_value != Some(disk_theme) {
                        self.last_theme_file_value = Some(disk_theme);
                        if self.theme != disk_theme {
                            self.theme = disk_theme;
                            external_theme_changed = true;
                        }
                    }
                }
            }
        }

        let mut changed = external_theme_changed;
        if self.lock.tick(self.theme, now) {
            if self.lock.is_locked() {
                self.close_popups();
            }
            changed = true;
        }

        let idle_now = self.lock.idle_state(self.theme, now);
        if matches!(idle_now, IdleState::Dimmed { .. })
            && !self.idle_term_notified
            && self.has_open_terminal()
        {
            self.idle_term_notified = true;
            self.notify("AmeDE", IDLE_TERM_NOTICE, Urgency::Normal, now);
            notif_changed = true;
        }

        let is_oled_blanked = idle_now == IdleState::OledBlanked;
        if notif_changed && !is_oled_blanked {
            changed = true;
        }

        if !self.lock.is_locked() && self.status.tick(now, STATUS_POLL_INTERVAL) {
            changed = true;
        }

        let minute = current_minute_bucket();
        if minute != self.last_minute_bucket {
            self.last_minute_bucket = minute;
            changed = true;
        }

        if self.lock.is_locked() {
            let shift = self.lock.oled_shift(self.theme, now);
            if shift != self.last_oled_shift {
                self.last_oled_shift = shift;
                changed = true;
            }
        }

        changed
    }

    /// Next instant at which `tick()` may have work to perform.
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let mut earliest: Option<Instant> = None;
        let mut consider = |candidate: Option<Instant>| {
            if let Some(t) = candidate {
                earliest = Some(match earliest {
                    Some(cur) => cur.min(t),
                    None => t,
                });
            }
        };

        consider(self.notifications.next_expiry());
        consider(self.lock.next_deadline(self.theme, now));
        if !self.lock.is_locked() {
            consider(self.status.next_deadline(now, STATUS_POLL_INTERVAL));
            let secs_now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let to_next_min = 60 - (secs_now % 60);
            consider(now.checked_add(Duration::from_secs(to_next_min)));
        }
        if self.spool_path.is_some() || self.spool_dir.is_some() || self.theme_file.is_some() {
            consider(self.last_spool_poll.checked_add(SPOOL_POLL_INTERVAL));
        }
        earliest
    }

    pub fn draw(
        &mut self,
        width: u32,
        height: u32,
        pixels: &mut [u32],
        hover: Option<Action>,
        now: Instant,
    ) -> Result<(), Box<dyn Error>> {
        let len = pixel_count(width, height)?;
        let pixels = pixels.get_mut(..len).ok_or("short window buffer")?;

        let idle_state = self.lock.idle_state(self.theme, now);
        if idle_state == IdleState::OledBlanked {
            pixels.fill(0x0000_0000);
            let layout = Layout::for_design(width, height, self.design);
            let mut frame = Frame {
                canvas: Canvas::new(pixels, width, height, width as usize)?,
                width,
                height,
                layout,
                font: &self.font,
            };
            self.draw_oled_blank(&mut frame, layout, now);
            return Ok(());
        }

        let key = (width, height, self.theme);
        if self.background_key != Some(key) {
            self.background.resize(len, 0);
            crate::wallpaper::draw(self.theme, width, height, &mut self.background);
            self.background_key = Some(key);
        }
        pixels.copy_from_slice(&self.background);
        let layout = Layout::for_design(width, height, self.design);
        let mut frame = Frame {
            canvas: Canvas::new(pixels, width, height, width as usize)?,
            width,
            height,
            layout,
            font: &self.font,
        };
        let p = self.theme.palette();
        let fg = p.fg;
        let muted = p.muted;
        let accent = p.accent;
        let panel = p.surface;
        let island_fill = Color {
            a: panel.a.min(224),
            ..panel
        };
        let island_border = Color { a: 110, ..p.border };

        // Morphing capsule (default): a single bottom bar that expands
        // into the launcher/control/power panels. AMEDE_DESIGN=floating
        // selects the glass island chrome instead.
        if self.design == Design::Capsule {
            if self.lock.is_locked() {
                self.draw_lock_screen(&mut frame, layout, hover, now, p);
                return Ok(());
            }
            if self.hover_state.0 != hover {
                self.hover_state = (hover, now);
            }
            self.draw_capsule_chrome(&mut frame, layout, hover, now);
            self.draw_notifications(&mut frame, layout, hover, p);
            if let IdleState::Dimmed { opacity } = idle_state {
                frame.fill_screen(Color::rgba(0, 0, 0, opacity));
            }
            return Ok(());
        }

        // Top bar — 3 floating Material-You / illogical-impulse pill islands
        // 1) Left island: AmeOS emblem + theme selector chips
        let left_island = layout.left_island();
        frame.glass_card(left_island, 19, island_fill, island_border);
        frame.rounded(
            Rect::new(left_island.x + 9, left_island.y + 7, 24, 24),
            12,
            accent,
        );
        frame.rounded(
            Rect::new(left_island.x + 14, left_island.y + 13, 14, 12),
            4,
            p.logo_inner,
        );
        frame.rect(
            Rect::new(left_island.x + 19, left_island.y + 15, 4, 8),
            accent,
        );
        frame.rect(
            Rect::new(left_island.x + 42, left_island.y + 11, 1, 16),
            island_border,
        );

        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            let r = layout.theme_button(index);
            let selected = theme == self.theme;
            if selected {
                frame.glass_card(r, 14, Color { a: 48, ..accent }, Color { a: 130, ..accent });
            } else if hover == Some(Action::Theme(theme)) {
                frame.rounded(r, 14, Color { a: 28, ..accent });
            }
            frame.rounded(Rect::new(r.x + 10, r.y + 10, 8, 8), 4, theme.accent());
            frame.text(
                r.x + 24,
                r.y + 19,
                12.0,
                if selected { fg } else { muted },
                theme.name(),
            );
        }

        // 2) Center island: Hyprland-style workspace pills + live clock & date
        let center_island = layout.center_island();
        frame.glass_card(center_island, 19, island_fill, island_border);
        let ws_base_x = center_island.x + 14;
        let ws_y = center_island.y + 10;
        let mut cursor_x = ws_base_x;
        for ws in 1..=5 {
            if ws == 1 {
                frame.rounded(Rect::new(cursor_x, ws_y, 28, 18), 9, accent);
                frame.text_centered(cursor_x + 14, ws_y + 13, 11.0, p.logo_inner, "1");
                cursor_x += 34;
            } else {
                frame.rounded(
                    Rect::new(cursor_x, ws_y + 5, 8, 8),
                    4,
                    Color { a: 95, ..muted },
                );
                cursor_x += 16;
            }
        }
        frame.rect(
            Rect::new(center_island.x + 142, center_island.y + 11, 1, 16),
            island_border,
        );
        let clock_rect = layout.clock_pill();
        let (time_str, date_str) = self.lock.format_now();
        let short_date = date_str.split(',').next().unwrap_or(&date_str).trim();
        let clock_label = if short_date.is_empty() {
            time_str
        } else {
            format!("{time_str} · {short_date}")
        };
        frame.text_centered(
            clock_rect.x + clock_rect.width as i32 / 2,
            clock_rect.y + 19,
            12.5,
            fg,
            &clock_label,
        );

        // 3) Right island: system status pill, DND chip, lock & power icon buttons
        let right_island = layout.right_island();
        frame.glass_card(right_island, 19, island_fill, island_border);

        let status_rect = layout.status_button();
        let status_label = self
            .status
            .current
            .compact_label()
            .unwrap_or_else(|| "Система".to_owned());
        if self.control_center {
            frame.glass_card(
                status_rect,
                14,
                Color { a: 52, ..accent },
                Color { a: 135, ..accent },
            );
        } else if hover == Some(Action::ControlCenter) {
            frame.rounded(status_rect, 14, Color { a: 32, ..accent });
        } else {
            frame.rounded(
                status_rect,
                14,
                Color {
                    a: 150,
                    ..p.surface_alt
                },
            );
        }
        let net_connected = self
            .status
            .current
            .network
            .as_ref()
            .is_some_and(|n| n.connected);
        frame.rounded(
            Rect::new(status_rect.x + 10, status_rect.y + 10, 8, 8),
            4,
            if net_connected { p.ok } else { accent },
        );
        frame.text_clipped(
            status_rect.x + 24,
            status_rect.y + 19,
            status_rect.width as i32 - 34,
            11.5,
            if self.control_center { fg } else { muted },
            &status_label,
        );

        let dnd_rect = layout.dnd_button();
        let dnd = self.notifications.do_not_disturb();
        if dnd {
            frame.glass_card(
                dnd_rect,
                14,
                Color {
                    a: 58,
                    ..p.danger_soft
                },
                Color {
                    a: 130,
                    ..p.danger_soft
                },
            );
        } else if hover == Some(Action::ToggleDnd) {
            frame.rounded(dnd_rect, 14, Color { a: 30, ..accent });
        } else {
            frame.rounded(
                dnd_rect,
                14,
                Color {
                    a: 130,
                    ..p.surface_alt
                },
            );
        }
        let active_notifs = self.notifications.active_count();
        let suppressed_notifs = self.notifications.suppressed_count();
        let dnd_label = if dnd {
            if suppressed_notifs > 0 {
                format!("Тихо {suppressed_notifs}")
            } else {
                "Тихо".to_owned()
            }
        } else if active_notifs > 0 {
            format!("Увед. {active_notifs}")
        } else {
            "Увед.".to_owned()
        };
        frame.rounded(
            Rect::new(dnd_rect.x + 10, dnd_rect.y + 11, 6, 6),
            3,
            if dnd {
                p.danger_soft
            } else if active_notifs > 0 {
                accent
            } else {
                muted
            },
        );
        frame.text_clipped(
            dnd_rect.x + 21,
            dnd_rect.y + 19,
            dnd_rect.width as i32 - 28,
            11.5,
            if dnd { p.danger_text } else { fg },
            &dnd_label,
        );

        // Lock icon button (compact circular pill)
        let lock_rect = layout.lock_button();
        if hover == Some(Action::Lock) {
            frame.rounded(lock_rect, 14, Color { a: 44, ..accent });
        } else {
            frame.rounded(
                lock_rect,
                14,
                Color {
                    a: 120,
                    ..p.surface_alt
                },
            );
        }
        let lock_cx = lock_rect.x + lock_rect.width as i32 / 2;
        let lock_cy = lock_rect.y + lock_rect.height as i32 / 2;
        frame.rounded(Rect::new(lock_cx - 5, lock_cy - 1, 10, 8), 2, accent);
        frame.rounded(Rect::new(lock_cx - 3, lock_cy - 6, 6, 6), 3, accent);
        frame.rounded(
            Rect::new(lock_cx - 2, lock_cy - 4, 4, 3),
            1,
            Color { a: 255, ..panel },
        );

        // Power icon button (compact circular pill)
        let pwr_rect = layout.power_button();
        if self.power_menu {
            frame.glass_card(
                pwr_rect,
                14,
                Color {
                    a: 68,
                    ..p.danger_soft
                },
                Color {
                    a: 150,
                    ..p.danger_soft
                },
            );
        } else if hover == Some(Action::PowerMenu) {
            frame.rounded(
                pwr_rect,
                14,
                Color {
                    a: 42,
                    ..p.danger_soft
                },
            );
        } else {
            frame.rounded(
                pwr_rect,
                14,
                Color {
                    a: 120,
                    ..p.surface_alt
                },
            );
        }
        let pwr_cx = pwr_rect.x + pwr_rect.width as i32 / 2;
        let pwr_cy = pwr_rect.y + pwr_rect.height as i32 / 2;
        let panel_opaque = Color { a: 255, ..panel };
        frame.rounded(Rect::new(pwr_cx - 6, pwr_cy - 6, 12, 12), 6, p.danger_soft);
        frame.rounded(Rect::new(pwr_cx - 4, pwr_cy - 4, 8, 8), 4, panel_opaque);
        frame.rect(Rect::new(pwr_cx - 2, pwr_cy - 7, 4, 4), panel_opaque);
        frame.rounded(Rect::new(pwr_cx - 1, pwr_cy - 8, 2, 6), 1, fg);

        // Bottom floating pill dock
        let left = layout.dock_button(0);
        frame.glass_card(
            Rect::new(left.x - 8, left.y - 7, 356, 56),
            20,
            island_fill,
            island_border,
        );
        for (index, action, label) in [
            (0, Action::Launcher, "Приложения"),
            (1, Action::Terminal, "Терминал"),
        ] {
            let r = layout.dock_button(index);
            let active = index == 0 && self.launcher;
            if active {
                frame.glass_card(r, 13, Color { a: 48, ..accent }, Color { a: 125, ..accent });
            } else if hover == Some(action) {
                frame.rounded(r, 13, Color { a: 32, ..accent });
            } else {
                frame.rounded(
                    r,
                    13,
                    Color {
                        a: 110,
                        ..p.surface_alt
                    },
                );
            }
            frame.rounded(Rect::new(r.x + 8, r.y + 7, 28, 28), 9, p.icon_bg);
            if index == 0 {
                for y in [0, 7] {
                    for x in [0, 7] {
                        frame.rounded(Rect::new(r.x + 16 + x, r.y + 15 + y, 5, 5), 1, accent);
                    }
                }
            } else {
                frame.text(r.x + 13, r.y + 26, 13.5, accent, ">_");
            }
            frame.text(r.x + 45, r.y + 26, 14.0, fg, label);
            if active || hover == Some(action) {
                frame.rounded(
                    Rect::new(
                        r.x + r.width as i32 / 2 - 10,
                        r.y + r.height as i32 - 3,
                        20,
                        3,
                    ),
                    1,
                    accent,
                );
            }
        }

        // Application launcher menu (Overview card)
        if self.launcher && !self.lock.is_locked() {
            let app_count = self.apps.len().min(4);
            let r = layout.launcher(app_count);
            frame.glass_card(r, 20, Color { a: 242, ..panel }, island_border);
            frame.text(r.x + 18, r.y + 28, 15.0, fg, "Приложения");
            frame.text(
                r.x + r.width as i32 - 110,
                r.y + 27,
                11.0,
                muted,
                "Быстрый запуск",
            );
            for (idx, action, label, shortcut) in [
                (0, Action::Terminal, "Открыть терминал", "T"),
                (1, Action::ControlCenter, "Центр управления", "C"),
                (2, Action::Lock, "Заблокировать экран", "L"),
            ] {
                let item = layout.launcher_item(app_count, idx);
                let highlighted = hover == Some(action) || idx == 0;
                if highlighted {
                    frame.rounded(
                        item,
                        12,
                        Color {
                            a: if hover == Some(action) { 58 } else { 30 },
                            ..accent
                        },
                    );
                } else {
                    frame.rounded(
                        item,
                        12,
                        Color {
                            a: 110,
                            ..p.surface_alt
                        },
                    );
                }
                frame.text(item.x + 14, item.y + 26, 14.0, fg, label);
                let badge = Rect::new(item.x + item.width as i32 - 34, item.y + 10, 24, 22);
                frame.rounded(badge, 7, Color { a: 36, ..accent });
                frame.text_centered(badge.x + 12, badge.y + 15, 11.5, accent, shortcut);
            }
            if app_count > 0 {
                frame.rect(
                    Rect::new(r.x + 16, r.y + 197, r.width - 32, 1),
                    island_border,
                );
                frame.text(r.x + 18, r.y + 213, 11.5, muted, "Установленные приложения");
                for (idx, app) in self.apps.iter().take(app_count).enumerate() {
                    let item = layout.launcher_app_item(app_count, idx);
                    let action = Action::LaunchApp(idx);
                    if hover == Some(action) {
                        frame.rounded(item, 10, Color { a: 52, ..accent });
                    } else {
                        frame.rounded(item, 10, p.surface_alt);
                    }
                    frame.rounded(Rect::new(item.x + 10, item.y + 13, 8, 8), 4, accent);
                    frame.text_clipped(
                        item.x + 26,
                        item.y + 22,
                        item.width as i32 - 38,
                        13.5,
                        fg,
                        &app.name,
                    );
                }
            }
        }

        // Notification toasts (never reveal notification text on lock screen)
        if !self.lock.is_locked() {
            self.draw_notifications(&mut frame, layout, hover, p);
        }

        // Power & session dropdown menu (rendered above toasts while unlocked)
        if self.power_menu && !self.lock.is_locked() {
            self.draw_power_menu(&mut frame, layout, hover, p);
        }

        // Control Center dropdown (rendered above toasts while unlocked)
        if self.control_center && !self.lock.is_locked() {
            self.draw_control_center(&mut frame, layout, hover, p);
        }

        // Idle dimming veil (especially important for OLED static chrome protection)
        if let IdleState::Dimmed { opacity } = idle_state {
            frame.fill_screen(Color::rgba(0, 0, 0, opacity));
        }

        // Lock screen overlay
        if self.lock.is_locked() {
            self.draw_lock_screen(&mut frame, layout, hover, now, p);
        }

        Ok(())
    }

    fn draw_power_menu(
        &self,
        frame: &mut Frame<'_>,
        layout: Layout,
        hover: Option<Action>,
        p: &ThemePalette,
    ) {
        let r = layout.power_menu();
        frame.glass_card(
            r,
            18,
            Color {
                a: 242,
                ..p.surface
            },
            Color { a: 110, ..p.border },
        );
        frame.text(r.x + 16, r.y + 28, 13.5, p.muted, "Сеанс и питание");

        let items = [
            (0, Action::Lock, "Заблокировать", Some("L"), false),
            (
                1,
                Action::SessionLogout,
                "Завершить сеанс",
                Some("Q"),
                false,
            ),
            (
                2,
                Action::SystemPower(PowerAction::Suspend),
                "Сон",
                None,
                false,
            ),
            (
                3,
                Action::SystemPower(PowerAction::Reboot),
                if self.pending_power == Some(PowerAction::Reboot) {
                    "Подтвердить перезагрузку?"
                } else {
                    "Перезагрузка"
                },
                None,
                true,
            ),
            (
                4,
                Action::SystemPower(PowerAction::Shutdown),
                if self.pending_power == Some(PowerAction::Shutdown) {
                    "Подтвердить выключение?"
                } else {
                    "Выключение"
                },
                None,
                true,
            ),
        ];

        for (idx, action, label, shortcut, destructive) in items {
            let item = layout.power_menu_item(idx);
            let confirming = matches!(
                action,
                Action::SystemPower(p) if self.pending_power == Some(p)
            );
            let is_hovered = hover == Some(action);
            if confirming || is_hovered {
                let tint = if destructive { p.danger } else { p.accent };
                frame.rounded(
                    item,
                    8,
                    Color {
                        a: if confirming { 88 } else { 44 },
                        ..tint
                    },
                );
            }
            let text_color = if confirming {
                p.danger_text
            } else if destructive {
                p.danger_soft
            } else {
                p.fg
            };
            frame.text_clipped(
                item.x + 12,
                item.y + 24,
                item.width as i32 - 36,
                13.5,
                text_color,
                label,
            );
            if let Some(key) = shortcut {
                frame.text(
                    item.x + item.width as i32 - 22,
                    item.y + 24,
                    12.5,
                    p.accent,
                    key,
                );
            }
        }
    }

    fn draw_control_center(
        &self,
        frame: &mut Frame<'_>,
        layout: Layout,
        hover: Option<Action>,
        p: &ThemePalette,
    ) {
        let r = layout.control_center();
        frame.glass_card(
            r,
            20,
            Color {
                a: 242,
                ..p.surface
            },
            Color { a: 110, ..p.border },
        );
        frame.text(r.x + 16, r.y + 28, 14.5, p.fg, "Центр управления");
        if let Some(os_name) = &self.status.current.os_name {
            frame.text_clipped(r.x + 190, r.y + 28, 136, 11.5, p.muted, os_name);
        }

        // Audio controls card
        let audio_card = layout.cc_audio_card();
        frame.rounded(audio_card, 14, p.surface_alt);
        let (vol_pct, muted) = match &self.status.current.audio {
            Some(a) => (a.percent, a.muted),
            None => (0, true),
        };
        let audio_label = match &self.status.current.audio {
            Some(a) if a.muted => format!("Без звука ({}%)", a.percent),
            Some(a) => format!("{}%", a.percent),
            None => "Нет микшера".to_owned(),
        };
        frame.text(audio_card.x + 12, audio_card.y + 20, 13.0, p.fg, "Звук");
        frame.text_clipped(
            audio_card.x + 180,
            audio_card.y + 20,
            124,
            12.0,
            if muted { p.danger_text } else { p.accent },
            &audio_label,
        );

        let bar_w = audio_card.width - 24;
        frame.rounded(
            Rect::new(audio_card.x + 12, audio_card.y + 30, bar_w, 6),
            3,
            p.surface_elevated,
        );
        let fill_w = (u32::from(vol_pct) * bar_w) / 100;
        if fill_w > 0 {
            frame.rounded(
                Rect::new(audio_card.x + 12, audio_card.y + 30, fill_w.max(6), 6),
                3,
                if muted { p.muted } else { p.accent },
            );
            let thumb_x = (audio_card.x + 12 + fill_w as i32 - 6)
                .clamp(audio_card.x + 10, audio_card.x + 12 + bar_w as i32 - 12);
            frame.rounded(
                Rect::new(thumb_x, audio_card.y + 27, 12, 12),
                6,
                if muted { p.muted } else { p.fg },
            );
        }

        let mute_lbl = if muted {
            "Вкл. звук"
        } else {
            "Без звука"
        };
        for (btn, action, lbl) in [
            (layout.cc_vol_down(), Action::VolumeDown, "−5%"),
            (layout.cc_vol_mute(), Action::ToggleMute, mute_lbl),
            (layout.cc_vol_up(), Action::VolumeUp, "+5%"),
        ] {
            let is_hover = hover == Some(action);
            let bg = if is_hover {
                Color { a: 72, ..p.accent }
            } else {
                p.surface_elevated
            };
            frame.rounded(btn, 7, bg);
            frame.text_centered(btn.x + btn.width as i32 / 2, btn.y + 16, 12.0, p.fg, lbl);
        }

        // Brightness controls card (`backlight(8)` on FreeBSD)
        let bright_card = layout.cc_brightness_card();
        frame.rounded(bright_card, 14, p.surface_alt);
        let (bright_pct, bright_label) = match self.status.current.brightness {
            Some(pct) => (pct, format!("{pct}%")),
            None => (0, "Нет датчика".to_owned()),
        };
        frame.text(
            bright_card.x + 12,
            bright_card.y + 20,
            13.0,
            p.fg,
            "Яркость",
        );
        frame.text_clipped(
            bright_card.x + 180,
            bright_card.y + 20,
            124,
            12.0,
            if self.status.current.brightness.is_some() {
                p.accent
            } else {
                p.muted
            },
            &bright_label,
        );
        let b_bar_w = bright_card.width - 24;
        frame.rounded(
            Rect::new(bright_card.x + 12, bright_card.y + 29, b_bar_w, 6),
            3,
            p.surface_elevated,
        );
        let b_fill_w = (u32::from(bright_pct) * b_bar_w) / 100;
        if b_fill_w > 0 {
            frame.rounded(
                Rect::new(bright_card.x + 12, bright_card.y + 29, b_fill_w.max(6), 6),
                3,
                p.warn,
            );
            let thumb_x = (bright_card.x + 12 + b_fill_w as i32 - 6)
                .clamp(bright_card.x + 10, bright_card.x + 12 + b_bar_w as i32 - 12);
            frame.rounded(Rect::new(thumb_x, bright_card.y + 26, 12, 12), 6, p.fg);
        }
        for (btn, action, lbl) in [
            (layout.cc_bright_down(), Action::BrightnessDown, "−10%"),
            (layout.cc_bright_up(), Action::BrightnessUp, "+10%"),
        ] {
            let is_hover = hover == Some(action);
            let bg = if is_hover {
                Color { a: 72, ..p.accent }
            } else {
                p.surface_elevated
            };
            frame.rounded(btn, 7, bg);
            frame.text_centered(btn.x + btn.width as i32 / 2, btn.y + 16, 12.0, p.fg, lbl);
        }

        // Network, Battery, RAM & Uptime card
        let sys_card = layout.cc_system_card();
        frame.rounded(sys_card, 14, p.surface_alt);

        let (net_dot, net_text) = match &self.status.current.network {
            Some(n) if n.connected && n.is_wifi => (p.ok, format!("Wi-Fi · {}", n.iface)),
            Some(n) if n.connected => (p.ok, format!("Ethernet · {}", n.iface)),
            Some(n) => (p.danger_soft, format!("Отключено · {}", n.iface)),
            None => (p.muted, "Сеть: нет данных".to_owned()),
        };
        frame.rounded(
            Rect::new(sys_card.x + 12, sys_card.y + 14, 8, 8),
            4,
            net_dot,
        );
        frame.text_clipped(
            sys_card.x + 28,
            sys_card.y + 22,
            sys_card.width as i32 - 40,
            12.5,
            p.fg,
            &net_text,
        );

        let bat_part = match (&self.status.current.battery, self.status.current.ac_online) {
            (Some(b), _) if b.charging => format!("Батарея {}% (зарядка)", b.percent),
            (Some(b), Some(true)) => format!("Батарея {}% (от сети)", b.percent),
            (Some(b), _) => format!("Батарея {}%", b.percent),
            (None, Some(true)) => "Питание от сети".to_owned(),
            (None, Some(false)) => "От батареи (нет данных %)".to_owned(),
            (None, None) => "Питание: нет данных".to_owned(),
        };
        let pwr_line = match self.status.current.uptime_secs {
            Some(secs) => format!("{bat_part} · {}", format_uptime(secs)),
            None => bat_part,
        };
        frame.rounded(
            Rect::new(sys_card.x + 12, sys_card.y + 38, 8, 8),
            4,
            p.accent,
        );
        frame.text_clipped(
            sys_card.x + 28,
            sys_card.y + 46,
            sys_card.width as i32 - 40,
            12.0,
            p.muted,
            &pwr_line,
        );

        let (mem_text, mem_pct) = match self.status.current.memory {
            Some(m) => {
                let used_gb = m.used_mib as f64 / 1024.0;
                let total_gb = m.total_mib as f64 / 1024.0;
                let pct = m.percent();
                (
                    format!("ОЗУ: {used_gb:.1} / {total_gb:.1} ГБ ({pct}%)"),
                    pct,
                )
            }
            None => ("ОЗУ: нет данных".to_owned(), 0),
        };
        frame.text_clipped(
            sys_card.x + 12,
            sys_card.y + 70,
            sys_card.width as i32 - 24,
            12.0,
            p.fg,
            &mem_text,
        );
        let mem_bar_w = sys_card.width - 24;
        frame.rounded(
            Rect::new(sys_card.x + 12, sys_card.y + 80, mem_bar_w, 6),
            3,
            p.surface_elevated,
        );
        let mem_fill_w = (u32::from(mem_pct) * mem_bar_w) / 100;
        if mem_fill_w > 0 {
            let mem_color = if mem_pct >= 85 {
                p.danger
            } else if mem_pct >= 65 {
                p.warn
            } else {
                p.ok
            };
            frame.rounded(
                Rect::new(sys_card.x + 12, sys_card.y + 80, mem_fill_w.max(6), 6),
                3,
                mem_color,
            );
        }

        // Quick actions row
        let dnd_active = self.notifications.do_not_disturb();
        let dnd_btn = layout.cc_dnd_button();
        let dnd_bg = if dnd_active {
            Color {
                a: 72,
                ..p.danger_soft
            }
        } else if hover == Some(Action::ToggleDnd) {
            Color { a: 52, ..p.accent }
        } else {
            p.surface_alt
        };
        frame.rounded(dnd_btn, 9, dnd_bg);
        frame.text_centered(
            dnd_btn.x + dnd_btn.width as i32 / 2,
            dnd_btn.y + 23,
            12.5,
            if dnd_active { p.danger_text } else { p.fg },
            if dnd_active {
                "Тихо: вкл."
            } else {
                "Не беспокоить"
            },
        );

        let term_btn = layout.cc_terminal_button();
        let term_bg = if hover == Some(Action::Terminal) {
            Color { a: 52, ..p.accent }
        } else {
            p.surface_alt
        };
        frame.rounded(term_btn, 9, term_bg);
        frame.text_centered(
            term_btn.x + term_btn.width as i32 / 2,
            term_btn.y + 23,
            12.5,
            p.fg,
            "Терминал",
        );
    }

    fn draw_notifications(
        &self,
        frame: &mut Frame<'_>,
        layout: Layout,
        hover: Option<Action>,
        p: &ThemePalette,
    ) {
        for (index, notif) in self.notifications.visible().into_iter().enumerate() {
            let r = self.toast(layout, index);
            if r.height == 0 {
                break;
            }
            let strip_color = match notif.urgency {
                Urgency::Critical => p.danger,
                Urgency::Normal => p.accent,
                Urgency::Low => p.muted,
            };
            let is_hovered = hover == Some(Action::DismissNotification(notif.id));
            frame.rounded(
                r,
                p.radius_card,
                if is_hovered {
                    p.surface_hover
                } else {
                    p.surface_alt
                },
            );
            frame.rounded(
                Rect::new(r.x + 6, r.y + 10, 4, r.height - 20),
                2,
                strip_color,
            );

            let close = close_button_rect(r);
            if is_hovered {
                frame.rounded(
                    close,
                    6,
                    Color {
                        a: 48,
                        ..strip_color
                    },
                );
            }
            frame.text(close.x + 6, close.y + 16, 14.0, p.muted, "×");

            let text_max = r.width as i32 - 54;
            frame.text_clipped(r.x + 18, r.y + 26, text_max, 14.0, p.fg, &notif.title);
            if !notif.body.is_empty() {
                frame.text_clipped(r.x + 18, r.y + 49, text_max, 12.5, p.muted, &notif.body);
            }
        }
    }

    fn draw_lock_screen(
        &self,
        frame: &mut Frame<'_>,
        layout: Layout,
        hover: Option<Action>,
        now: Instant,
        p: &ThemePalette,
    ) {
        frame.fill_screen(p.lock_veil);

        let shift = self.lock.oled_shift(self.theme, now);
        let card = layout.lock_card(shift);
        frame.glass_card(
            card,
            p.radius_panel,
            p.lock_card,
            Color { a: 120, ..p.border },
        );

        let (time_str, date_str) = self.lock.format_now();
        let card_cx = card.x + card.width as i32 / 2;
        frame.text_centered(card_cx, card.y + 62, 42.0, p.fg, &time_str);
        frame.text_centered(card_cx, card.y + 88, 14.0, p.muted, &date_str);

        let user_line = format!("Экран заблокирован · {}", self.lock.user_label());
        frame.text_clipped(
            card.x + 28,
            card.y + 122,
            card.width as i32 - 56,
            14.0,
            p.accent,
            &user_line,
        );

        // Passcode input field or quick-unlock hint
        let input_box = Rect::new(card.x + 28, card.y + 138, card.width - 56, 36);
        frame.rounded(input_box, p.radius_control, p.surface_elevated);
        if self.lock.requires_passcode() {
            let dots = if self.lock.input_len() == 0 {
                "Введите код доступа...".to_owned()
            } else {
                "•".repeat(self.lock.input_len().min(28))
            };
            let color = if self.lock.input_len() == 0 {
                p.muted
            } else {
                p.fg
            };
            frame.text_clipped(
                input_box.x + 12,
                input_box.y + 23,
                input_box.width as i32 - 24,
                14.0,
                color,
                &dots,
            );
        } else {
            frame.text_clipped(
                input_box.x + 12,
                input_box.y + 23,
                input_box.width as i32 - 24,
                13.0,
                p.muted,
                "Нажмите Enter для разблокировки",
            );
        }

        if let Some(status) = self.lock.status_message() {
            frame.text_clipped(
                card.x + 28,
                card.y + 194,
                card.width as i32 - 56,
                12.5,
                p.danger_soft,
                status,
            );
        } else if !self.notifications.is_empty() {
            let badge = format!("Скрытых уведомлений: {}", self.notifications.active_count());
            frame.text_clipped(
                card.x + 28,
                card.y + 194,
                card.width as i32 - 56,
                12.5,
                p.muted,
                &badge,
            );
        }

        let btn = layout.unlock_button(shift);
        let btn_color = Color {
            a: if hover == Some(Action::UnlockButton) {
                96
            } else {
                56
            },
            ..p.accent
        };
        frame.rounded(btn, p.radius_control, btn_color);
        frame.text_centered(
            btn.x + btn.width as i32 / 2,
            btn.y + 27,
            15.0,
            p.fg,
            "Разблокировать",
        );
    }

    fn capsule_kind(&self) -> Option<CapsuleKind> {
        if self.power_menu {
            Some(CapsuleKind::Power)
        } else if self.control_center {
            Some(CapsuleKind::Control)
        } else if self.launcher {
            Some(CapsuleKind::Launcher)
        } else {
            None
        }
    }

    fn toast(&self, layout: Layout, index: usize) -> Rect {
        let mut r = toast_rect(layout.width, index);
        if self.design == Design::Capsule {
            r.y -= 66;
            if let Some((_, rows)) = self.capsule_panel_state(layout) {
                let panel = layout.capsule_panel(rows).0;
                if r.x < panel.x + panel.width as i32 + 8 && r.y + r.height as i32 + 8 > panel.y {
                    r.height = 0;
                }
            }
        }
        r
    }

    fn open_progress(&self, now: Instant) -> f32 {
        self.opened_at.map_or(1.0, |start| {
            let t = (now.saturating_duration_since(start).as_secs_f32() / 0.2).min(1.0);
            1.0 - (1.0 - t).powi(3)
        })
    }

    #[cfg(feature = "window")]
    pub fn animating(&self, now: Instant) -> bool {
        self.design == Design::Capsule
            && !self.lock.is_locked()
            && (self.open_progress(now) < 1.0
                || (self.hover_state.0.is_some()
                    && now.saturating_duration_since(self.hover_state.1)
                        < Duration::from_millis(120)))
    }

    fn matching_apps(&self) -> impl Iterator<Item = usize> + '_ {
        let q = self
            .search
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        self.apps.iter().enumerate().filter_map(move |(idx, app)| {
            (q.is_empty()
                || app.name.to_lowercase().contains(&q)
                || app.id.to_lowercase().contains(&q))
            .then_some(idx)
        })
    }

    fn app_page(&self, layout: Layout) -> (usize, usize, usize) {
        let total = if self.search.as_deref().unwrap_or_default().trim().is_empty() {
            self.apps.len()
        } else {
            self.matching_apps().count()
        };
        let visible = total.min(layout.capsule_max_rows() - 3);
        (self.app_offset.min(total - visible), visible, total)
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn scroll_apps(&mut self, layout: Layout, delta: isize) {
        let (start, visible, total) = self.app_page(layout);
        self.app_offset = start.saturating_add_signed(delta).min(total - visible);
        self.app_selection = None;
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn navigate_apps(&mut self, layout: Layout, delta: isize) {
        let (start, visible, total) = self.app_page(layout);
        if total == 0 {
            return;
        }
        let current = self.app_selection.unwrap_or(start);
        let target = current.saturating_add_signed(delta).min(total - 1);
        self.app_selection = Some(target);
        self.app_offset = start.clamp((target + 1).saturating_sub(visible), target);
    }

    fn selected_row(&self, layout: Layout) -> Option<usize> {
        if self.search.is_none() && self.app_selection.is_none() {
            return None;
        }
        let (start, visible, _) = self.app_page(layout);
        let index = self.app_selection.unwrap_or(start);
        (visible > 0).then(|| 3 + index.saturating_sub(start).min(visible - 1))
    }

    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub fn selected_app(&self, layout: Layout) -> Option<Action> {
        self.capsule_row_action(layout, CapsuleKind::Launcher, self.selected_row(layout)?)
    }

    fn capsule_panel_state(&self, layout: Layout) -> Option<(CapsuleKind, usize)> {
        let kind = self.capsule_kind()?;
        let rows = match kind {
            CapsuleKind::Launcher => {
                3 + self
                    .app_page(layout)
                    .1
                    .max(usize::from(self.search.is_some()))
            }
            CapsuleKind::Control | CapsuleKind::Power => 5,
        };
        Some((kind, rows))
    }

    fn capsule_row_action(
        &self,
        layout: Layout,
        kind: CapsuleKind,
        index: usize,
    ) -> Option<Action> {
        match kind {
            CapsuleKind::Launcher => match index {
                0 => Some(Action::Terminal),
                1 => Some(Action::ControlCenter),
                2 => Some(Action::Lock),
                n => self
                    .matching_apps()
                    .nth(self.app_page(layout).0 + n - 3)
                    .map(Action::LaunchApp),
            },
            CapsuleKind::Power => match index {
                0 => Some(Action::Lock),
                1 => Some(Action::SessionLogout),
                2 => Some(Action::SystemPower(PowerAction::Suspend)),
                3 => Some(Action::SystemPower(PowerAction::Reboot)),
                4 => Some(Action::SystemPower(PowerAction::Shutdown)),
                _ => None,
            },
            CapsuleKind::Control => match index {
                0 => Some(Action::ToggleMute),
                3 => Some(Action::ToggleDnd),
                _ => None,
            },
        }
    }

    /// Morphing capsule: one bottom bar that grows upward into a single
    /// continuous surface holding the launcher, control center or power
    /// actions. The bar remains the surface's footer zone.
    fn draw_capsule_chrome(
        &self,
        frame: &mut Frame<'_>,
        layout: Layout,
        hover: Option<Action>,
        now: Instant,
    ) {
        let p = self.theme.palette();
        let fg = p.fg;
        let muted = p.muted;
        let accent = p.accent;
        let panel = p.surface;
        let island_fill = Color {
            a: panel.a.min(224),
            ..panel
        };
        let island_border = Color { a: 110, ..p.border };
        let bar = layout.capsule_bar();
        let st = &self.status.current;
        let ui = f32::from(p.font_size_ui);
        let hover_alpha = (60.0
            * (now
                .saturating_duration_since(self.hover_state.1)
                .as_secs_f32()
                / 0.12)
                .min(1.0)) as u8;

        if let Some((kind, rows)) = self.capsule_panel_state(layout) {
            let (panel_rect, _, divider_y) = layout.capsule_panel(rows);
            let progress = self.open_progress(now);
            let rise = ((bar.y - panel_rect.y) as f32 * progress).round() as i32;
            let surface = Rect::new(bar.x, bar.y - rise, bar.width, bar.height + rise as u32);
            frame.glass_card(surface, p.radius_panel, island_fill, island_border);
            let (title, hint): (&str, &str) = match kind {
                CapsuleKind::Launcher => ("Приложения", ""),
                CapsuleKind::Control => {
                    ("Центр управления", st.os_name.as_deref().unwrap_or("AmeOS"))
                }
                CapsuleKind::Power => ("Сеанс и питание", "Esc · Закрыть"),
            };
            if rise >= 46 {
                frame.text(surface.x + 20, surface.y + 30, ui + 2.0, fg, title);
                if kind == CapsuleKind::Launcher {
                    let (start, shown, total) = self.app_page(layout);
                    if total > shown {
                        frame.text(
                            surface.x + 152,
                            surface.y + 29,
                            12.0,
                            muted,
                            &format!("{}–{} / {}", start + 1, start + shown, total),
                        );
                    }
                    let mut field = layout.search_field(rows);
                    field.y = surface.y + 9;
                    let focused = self.search.is_some();
                    frame.control(
                        field,
                        p,
                        focused,
                        hover == Some(Action::Search),
                        hover_alpha,
                    );
                    let query = self.search.as_deref().unwrap_or_default();
                    let label = if !focused {
                        "/   Поиск приложений".to_owned()
                    } else {
                        format!("Поиск: {query}│")
                    };
                    frame.text_clipped(
                        field.x + 14,
                        field.y + 20,
                        field.width as i32 - 28,
                        13.0,
                        if focused { fg } else { muted },
                        &label,
                    );
                } else {
                    frame.text_clipped(
                        surface.x + surface.width as i32 - 160,
                        surface.y + 29,
                        140,
                        12.0,
                        muted,
                        hint,
                    );
                }
            }

            match kind {
                CapsuleKind::Launcher => {
                    let quick = [
                        ("Открыть терминал", "T"),
                        ("Центр управления", "C"),
                        ("Заблокировать экран", "L"),
                    ];
                    let selected = self.selected_row(layout);
                    let mut visible_apps = self.matching_apps().skip(self.app_page(layout).0);
                    for idx in 0..rows {
                        let row = layout.capsule_row(rows, idx as i32);
                        let action = if idx < 3 {
                            self.capsule_row_action(layout, kind, idx)
                        } else {
                            visible_apps.next().map(Action::LaunchApp)
                        };
                        if row.y < surface.y + 46 {
                            continue;
                        }
                        let hovered = action.is_some() && hover == action;
                        let highlighted = hovered || selected == Some(idx);
                        frame.rounded(
                            row,
                            p.radius_card,
                            if highlighted {
                                Color {
                                    a: if hovered { hover_alpha } else { 34 },
                                    ..accent
                                }
                            } else {
                                Color {
                                    a: 110,
                                    ..p.surface_alt
                                }
                            },
                        );
                        if highlighted {
                            frame.rounded(Rect::new(row.x + 6, row.y + 9, 4, 26), 2, accent);
                        }
                        if let Some(&(label, keyhint)) = quick.get(idx) {
                            frame.text_clipped(
                                row.x + 16,
                                row.y + 27,
                                row.width as i32 - 70,
                                ui,
                                fg,
                                label,
                            );
                            let badge =
                                Rect::new(row.x + row.width as i32 - 52, row.y + 10, 40, 24);
                            frame.rounded(badge, p.radius_control, Color { a: 36, ..accent });
                            frame.text_centered(badge.x + 20, badge.y + 16, 12.0, accent, keyhint);
                        } else {
                            let Some(Action::LaunchApp(index)) = action else {
                                frame.text(row.x + 16, row.y + 27, ui, muted, "Ничего не найдено");
                                continue;
                            };
                            let app = &self.apps[index];
                            frame.app_icon(row, app, p);
                            frame.text_clipped(
                                row.x + 50,
                                row.y + 27,
                                row.width as i32 - 100,
                                ui,
                                fg,
                                &app.name,
                            );
                            if app.terminal {
                                frame.text(
                                    row.x + row.width as i32 - 40,
                                    row.y + 27,
                                    12.0,
                                    accent,
                                    ">_",
                                );
                            }
                        }
                    }
                }
                CapsuleKind::Control => {
                    for idx in 0..rows {
                        let row = layout.capsule_row(rows, idx as i32);
                        if row.y < surface.y + 46 {
                            continue;
                        }
                        match idx {
                            0 | 1 => {
                                frame.rounded(
                                    row,
                                    p.radius_card,
                                    Color {
                                        a: 110,
                                        ..p.surface_alt
                                    },
                                );
                                let (
                                    label,
                                    value,
                                    pct,
                                    fill_color,
                                    value_color,
                                    down,
                                    up,
                                    dn_lbl,
                                    up_lbl,
                                ) = if idx == 0 {
                                    let (pct, value, color) = match &st.audio {
                                        Some(a) if a.muted => {
                                            (a.percent, format!("{}%", a.percent), p.danger_text)
                                        }
                                        Some(a) => (a.percent, format!("{}%", a.percent), accent),
                                        None => (0, "—".to_owned(), muted),
                                    };
                                    let fill = if st.audio.as_ref().is_some_and(|a| a.muted) {
                                        muted
                                    } else {
                                        accent
                                    };
                                    (
                                        if st.audio.as_ref().is_some_and(|a| a.muted) {
                                            "Включить"
                                        } else {
                                            "Звук"
                                        },
                                        value,
                                        pct,
                                        fill,
                                        color,
                                        Action::VolumeDown,
                                        Action::VolumeUp,
                                        "−5%",
                                        "+5%",
                                    )
                                } else {
                                    let (pct, value, color) = match st.brightness {
                                        Some(v) => (v, format!("{v}%"), accent),
                                        None => (0, "—".to_owned(), muted),
                                    };
                                    (
                                        "Яркость",
                                        value,
                                        pct,
                                        p.warn,
                                        color,
                                        Action::BrightnessDown,
                                        Action::BrightnessUp,
                                        "−10%",
                                        "+10%",
                                    )
                                };
                                let slider = if idx == 0 {
                                    Slider::Volume
                                } else {
                                    Slider::Brightness
                                };
                                if idx == 0 {
                                    frame.control(
                                        layout.mute_button(),
                                        p,
                                        st.audio.as_ref().is_some_and(|a| a.muted),
                                        hover == Some(Action::ToggleMute),
                                        hover_alpha,
                                    );
                                }
                                frame.text_centered(row.x + 48, row.y + 27, 13.0, fg, label);
                                let drag = self.drag.filter(|(s, _)| *s == slider);
                                let (pct, value) =
                                    drag.map_or((pct, value), |(_, v)| (v, format!("{v}%")));
                                frame.text_centered(
                                    row.x + 120,
                                    row.y + 27,
                                    13.0,
                                    value_color,
                                    &value,
                                );
                                let area = layout.slider_track(slider);
                                let track = Rect::new(area.x, row.y + 19, area.width, 6);
                                frame.rounded(track, 3, p.surface_elevated);
                                let fill = u32::from(pct.min(100)) * track.width / 100;
                                frame.rounded(Rect::new(track.x, track.y, fill, 6), 3, fill_color);
                                let radius =
                                    if drag.is_some() || hover == Some(Action::Slider(slider)) {
                                        8
                                    } else {
                                        6
                                    };
                                frame.rounded(
                                    Rect::new(
                                        track.x + fill as i32 - radius,
                                        row.y + 22 - radius,
                                        (2 * radius) as u32,
                                        (2 * radius) as u32,
                                    ),
                                    radius,
                                    fg,
                                );
                                for (btn, action, lbl) in [
                                    (layout.capsule_row_minus(row), down, dn_lbl),
                                    (layout.capsule_row_plus(row), up, up_lbl),
                                ] {
                                    let bg = if hover == Some(action) {
                                        Color { a: 72, ..accent }
                                    } else {
                                        p.surface_elevated
                                    };
                                    frame.rounded(btn, p.radius_control, bg);
                                    frame.text_centered(
                                        btn.x + btn.width as i32 / 2,
                                        btn.y + 19,
                                        12.0,
                                        fg,
                                        lbl,
                                    );
                                }
                            }
                            2 => {
                                frame.rounded(
                                    row,
                                    p.radius_card,
                                    Color {
                                        a: 110,
                                        ..p.surface_alt
                                    },
                                );
                                let net_connected =
                                    st.network.as_ref().is_some_and(|n| n.connected);
                                frame.rounded(
                                    Rect::new(row.x + 14, row.y + 18, 8, 8),
                                    4,
                                    if net_connected { p.ok } else { p.danger_soft },
                                );
                                let net = st.network.as_ref().map_or("Сеть: —", |n| &n.iface);
                                let ram = st.memory.map_or_else(
                                    || "ОЗУ: —".to_owned(),
                                    |m| {
                                        format!(
                                            "ОЗУ: {:.1} / {:.1} ГБ",
                                            m.used_mib as f64 / 1024.0,
                                            m.total_mib as f64 / 1024.0
                                        )
                                    },
                                );
                                let uptime = st
                                    .uptime_secs
                                    .map(format_uptime)
                                    .unwrap_or_else(|| "—".into());
                                let info = format!(
                                    "{net}     ·     {ram}     ·     Время работы: {uptime}"
                                );
                                frame.text_clipped(
                                    row.x + 30,
                                    row.y + 27,
                                    row.width as i32 - 44,
                                    12.5,
                                    fg,
                                    &info,
                                );
                            }
                            3 => {
                                let dnd_active = self.notifications.do_not_disturb();
                                let bg = if dnd_active {
                                    Color {
                                        a: 72,
                                        ..p.danger_soft
                                    }
                                } else if hover == Some(Action::ToggleDnd) {
                                    Color { a: 52, ..accent }
                                } else {
                                    Color {
                                        a: 110,
                                        ..p.surface_alt
                                    }
                                };
                                frame.rounded(row, p.radius_card, bg);
                                frame.text(
                                    row.x + 14,
                                    row.y + 27,
                                    13.0,
                                    if dnd_active { p.danger_text } else { fg },
                                    if dnd_active {
                                        "Не беспокоить: вкл."
                                    } else {
                                        "Не беспокоить"
                                    },
                                );
                                let x = row.x + row.width as i32 - 54;
                                frame.rounded(
                                    Rect::new(x, row.y + 11, 40, 22),
                                    11,
                                    if dnd_active {
                                        accent
                                    } else {
                                        p.surface_elevated
                                    },
                                );
                                frame.rounded(
                                    Rect::new(
                                        x + if dnd_active { 21 } else { 3 },
                                        row.y + 14,
                                        16,
                                        16,
                                    ),
                                    8,
                                    if dnd_active { p.logo_inner } else { muted },
                                );
                            }
                            _ => {
                                for (i, theme) in Theme::ALL.into_iter().enumerate() {
                                    let chip = layout.capsule_theme_chip(row, i as i32);
                                    let selected = theme == self.theme;
                                    let hovered = hover == Some(Action::Theme(theme));
                                    frame.control(chip, p, selected, hovered, hover_alpha);
                                    frame.rounded(
                                        Rect::new(chip.x + 10, chip.y + 13, 8, 8),
                                        4,
                                        theme.accent(),
                                    );
                                    frame.text(
                                        chip.x + 24,
                                        chip.y + 22,
                                        13.0,
                                        if selected || hovered { fg } else { muted },
                                        theme.name(),
                                    );
                                }
                            }
                        }
                    }
                }
                CapsuleKind::Power => {
                    let pending = self.pending_power;
                    let items: [(Action, &str, Option<&str>, bool); 5] = [
                        (Action::Lock, "Заблокировать", Some("L"), false),
                        (Action::SessionLogout, "Завершить сеанс", Some("Q"), false),
                        (
                            Action::SystemPower(PowerAction::Suspend),
                            "Сон",
                            None,
                            false,
                        ),
                        (
                            Action::SystemPower(PowerAction::Reboot),
                            if pending == Some(PowerAction::Reboot) {
                                "Подтвердить перезагрузку?"
                            } else {
                                "Перезагрузка"
                            },
                            None,
                            true,
                        ),
                        (
                            Action::SystemPower(PowerAction::Shutdown),
                            if pending == Some(PowerAction::Shutdown) {
                                "Подтвердить выключение?"
                            } else {
                                "Выключение"
                            },
                            None,
                            true,
                        ),
                    ];
                    for (idx, (action, label, keyhint, destructive)) in items.iter().enumerate() {
                        let row = layout.capsule_row(rows, idx as i32);
                        if row.y < surface.y + 46 {
                            continue;
                        }
                        let confirming = matches!(
                            action,
                            Action::SystemPower(p) if pending == Some(*p)
                        );
                        let hovered = hover == Some(*action);
                        frame.rounded(
                            row,
                            p.radius_card,
                            if confirming {
                                Color {
                                    a: 88,
                                    ..if *destructive { p.danger } else { accent }
                                }
                            } else if hovered {
                                Color {
                                    a: 44,
                                    ..if *destructive { p.danger } else { accent }
                                }
                            } else {
                                Color {
                                    a: 110,
                                    ..p.surface_alt
                                }
                            },
                        );
                        frame.text_clipped(
                            row.x + 14,
                            row.y + 27,
                            row.width as i32 - 70,
                            13.5,
                            if confirming {
                                p.danger_text
                            } else if *destructive {
                                p.danger_soft
                            } else {
                                fg
                            },
                            label,
                        );
                        if let Some(keyhint) = keyhint {
                            let badge =
                                Rect::new(row.x + row.width as i32 - 52, row.y + 10, 40, 24);
                            frame.rounded(badge, p.radius_control, Color { a: 36, ..accent });
                            frame.text_centered(badge.x + 20, badge.y + 16, 12.0, accent, keyhint);
                        }
                    }
                }
            }

            if rise >= p.radius_panel {
                frame.rect(
                    Rect::new(panel_rect.x + 16, divider_y, panel_rect.width - 32, 1),
                    island_border,
                );
            }
        } else {
            frame.glass_card(bar, p.radius_panel, island_fill, island_border);
        }

        // Footer: emblem, clock/date, status, notifications
        // and the four quick actions.
        let by = bar.y;
        frame.rounded(Rect::new(bar.x + 14, by + 15, 28, 28), 14, accent);
        frame.rounded(Rect::new(bar.x + 19, by + 20, 18, 18), 9, p.logo_inner);
        frame.rect(Rect::new(bar.x + 26, by + 24, 4, 10), accent);
        let (time_str, date_str) = self.lock.format_now();
        let short_date = date_str.split(',').next().unwrap_or(&date_str).trim();
        let clock_x = bar.x + 93;
        frame.text_centered(clock_x, by + 27, 18.0, fg, &time_str);
        if !short_date.is_empty() {
            frame.text_centered(clock_x, by + 44, 12.0, muted, short_date);
        }
        let status = layout.capsule_status_rect();
        let bell = layout.capsule_bell_rect();
        for (zone, action, active) in [
            (status, Action::ControlCenter, self.control_center),
            (bell, Action::ToggleDnd, self.notifications.do_not_disturb()),
        ] {
            frame.rect(Rect::new(zone.x - 6, by + 14, 1, 30), island_border);
            if active || hover == Some(action) {
                frame.control(zone, p, active, hover == Some(action), hover_alpha);
            }
        }
        let cx = status.x + 10;
        let net_connected = st.network.as_ref().is_some_and(|n| n.connected);
        frame.rounded(
            Rect::new(cx, by + 25, 8, 8),
            4,
            if net_connected { p.ok } else { accent },
        );
        let status_label = st.compact_label().unwrap_or_else(|| "Система".to_owned());
        frame.text_clipped(cx + 14, by + 34, 156, 13.0, fg, &status_label);
        let cx = bell.x + 10;
        let dnd = self.notifications.do_not_disturb();
        let active_notifs = self.notifications.active_count();
        let suppressed = self.notifications.suppressed_count();
        let bell_label = if dnd {
            if suppressed > 0 {
                format!("Тихо {suppressed}")
            } else {
                "Тихо".to_owned()
            }
        } else if active_notifs > 0 {
            format!("Увед. {active_notifs}")
        } else {
            "Увед.".to_owned()
        };
        frame.rounded(
            Rect::new(cx, by + 26, 6, 6),
            3,
            if dnd {
                p.danger_soft
            } else if active_notifs > 0 {
                accent
            } else {
                muted
            },
        );
        frame.text_clipped(
            cx + 11,
            by + 34,
            78,
            13.0,
            if dnd { p.danger_text } else { fg },
            &bell_label,
        );

        let panel_opaque = Color { a: 255, ..panel };
        let button_actions = [
            Action::Launcher,
            Action::Terminal,
            Action::Lock,
            Action::PowerMenu,
        ];
        for (kind, action) in button_actions.iter().enumerate() {
            let btn = layout.capsule_button(kind as i32);
            let is_active = (kind == 0 && self.launcher) || (kind == 3 && self.power_menu);
            let is_hover = hover == Some(*action);
            frame.control(btn, p, is_active, is_hover, hover_alpha);
            let glyph = if is_active || is_hover { fg } else { accent };
            let bcx = btn.x + 17;
            let bcy = btn.y + 17;
            match kind {
                0 => {
                    // Mirror the tiles inside the rasterized button, including at fractional scales.
                    let b = layout.rect(btn);
                    let side = layout.pixel(6);
                    let inset = layout.pixel(16) - side;
                    for y in [inset, b.height as i32 - inset - side] {
                        for x in [inset, b.width as i32 - inset - side] {
                            frame.rounded_px(
                                Rect::new(b.x + x, b.y + y, side as u32, side as u32),
                                layout.pixel(2),
                                glyph,
                            );
                        }
                    }
                }
                1 => {
                    for i in 0..6 {
                        frame.rounded(Rect::new(bcx - 8 + i, bcy - 7 + i, 3, 3), 1, glyph);
                        frame.rounded(Rect::new(bcx - 8 + i, bcy + 4 - i, 3, 3), 1, glyph);
                    }
                    frame.rounded(Rect::new(bcx + 1, bcy + 5, 7, 2), 1, glyph);
                }
                2 => {
                    frame.rounded(Rect::new(bcx - 5, bcy - 8, 10, 12), 5, glyph);
                    frame.rounded(Rect::new(bcx - 3, bcy - 6, 6, 8), 3, panel_opaque);
                    frame.rounded(Rect::new(bcx - 7, bcy - 2, 14, 10), 3, glyph);
                    frame.rounded(Rect::new(bcx - 1, bcy + 1, 2, 4), 1, panel_opaque);
                }
                _ => {
                    frame.rounded(Rect::new(bcx - 7, bcy - 6, 14, 14), 7, p.danger_soft);
                    frame.rounded(Rect::new(bcx - 5, bcy - 4, 10, 10), 5, panel_opaque);
                    frame.rect(Rect::new(bcx - 3, bcy - 6, 6, 4), panel_opaque);
                    frame.rounded(Rect::new(bcx - 1, bcy - 8, 2, 8), 1, p.danger_soft);
                }
            }
        }
    }

    fn draw_oled_blank(&self, frame: &mut Frame<'_>, layout: Layout, now: Instant) {
        let p = Theme::Oled.palette();
        let shift = self.lock.oled_shift(Theme::Oled, now);
        let (time_str, date_str) = self.lock.format_now();
        let cx = layout.width / 2 + shift.0;
        let cy = layout.height / 2 + shift.1;
        // Very dim text to prevent OLED pixel wear while still showing lock state.
        frame.text_centered(cx, cy, 42.0, p.oled_dim_fg, &time_str);
        frame.text_centered(cx, cy + 28, 14.0, p.oled_dim_sub, &date_str);
    }
}

fn current_minute_bucket() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 60
}

struct Frame<'a> {
    canvas: Canvas<'a>,
    width: u32,
    height: u32,
    layout: Layout,
    font: &'a Font,
}

impl Frame<'_> {
    fn control(&mut self, rect: Rect, p: &ThemePalette, selected: bool, hovered: bool, alpha: u8) {
        let b = self.layout.rect(rect);
        let radius = self.layout.pixel(p.radius_control);
        if selected {
            let edge = self.layout.pixel(1).max(1);
            self.rounded_px(b, radius, p.accent);
            let inner = Rect::new(
                b.x + edge,
                b.y + edge,
                b.width.saturating_sub(2 * edge as u32),
                b.height.saturating_sub(2 * edge as u32),
            );
            self.rounded_px(
                inner,
                (radius - edge).max(0),
                Color {
                    a: 255,
                    ..p.surface_alt
                },
            );
            self.rounded_px(
                inner,
                (radius - edge).max(0),
                Color {
                    a: if hovered { alpha.max(32) } else { 32 },
                    ..p.accent
                },
            );
        } else {
            self.rounded_px(
                b,
                radius,
                Color {
                    a: 140,
                    ..p.surface_alt
                },
            );
            if hovered {
                self.rounded_px(
                    b,
                    radius,
                    Color {
                        a: alpha,
                        ..p.accent
                    },
                );
            }
        }
    }

    fn app_icon(&mut self, row: Rect, app: &DesktopApp, p: &ThemePalette) {
        let (x, y) = (row.x + 28, row.y + 22);
        let key = app.id.to_ascii_lowercase();
        let tint = p.term_bright[1 + key.bytes().map(usize::from).sum::<usize>() % 6];
        self.rounded(
            Rect::new(x - 13, y - 13, 26, 26),
            p.radius_control.min(9),
            Color { a: 35, ..tint },
        );
        if ["firefox", "chromium", "browser"]
            .iter()
            .any(|s| key.contains(s))
        {
            self.rounded(Rect::new(x - 8, y - 8, 16, 16), 8, tint);
            self.rounded(Rect::new(x - 6, y - 6, 12, 12), 6, p.logo_inner);
            self.rect(Rect::new(x - 6, y - 1, 12, 2), tint);
            self.rect(Rect::new(x - 1, y - 6, 2, 12), tint);
        } else if ["thunar", "nautilus", "dolphin", "filemanager"]
            .iter()
            .any(|s| key.contains(s))
        {
            self.rounded(Rect::new(x - 8, y - 6, 8, 6), 2, tint);
            self.rounded(Rect::new(x - 8, y - 4, 16, 11), 2, tint);
        } else if key.contains("display") || key.contains("ame-settings") {
            self.rounded(Rect::new(x - 8, y - 7, 16, 12), 2, tint);
            self.rect(Rect::new(x - 6, y - 5, 12, 8), p.logo_inner);
            self.rounded(Rect::new(x - 4, y + 6, 8, 2), 1, tint);
        } else {
            let initial = app
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            self.text_centered(x, y + 5, 14.0, tint, &initial);
        }
    }

    fn fill_screen(&mut self, color: Color) {
        self.canvas
            .rect(Rect::new(0, 0, self.width, self.height), color);
    }

    fn rect(&mut self, rect: Rect, color: Color) {
        self.canvas.rect(self.layout.rect(rect), color);
    }

    fn glass_card(&mut self, rect: Rect, radius: i32, fill: Color, border: Color) {
        let shadow = Rect::new(rect.x, rect.y + 2, rect.width, rect.height);
        self.rounded(shadow, radius, Color::rgba(0, 0, 0, 44));
        self.rounded(rect, radius, border);
        if rect.width > 2 && rect.height > 2 {
            let inner = Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2);
            self.rounded(inner, (radius - 1).max(0), fill);
        }
    }

    fn rounded(&mut self, rect: Rect, radius: i32, color: Color) {
        self.rounded_px(self.layout.rect(rect), self.layout.pixel(radius), color);
    }

    fn rounded_px(&mut self, r: Rect, radius: i32, color: Color) {
        let radius = radius.min(r.width as i32 / 2).min(r.height as i32 / 2);
        let height = r.height as i32;
        self.canvas.rect(
            Rect::new(r.x, r.y + radius, r.width, (height - radius * 2) as u32),
            color,
        );
        for row in 0..radius {
            let dy = f64::from(radius - row) - 0.5;
            let inset = radius - (f64::from(radius).powi(2) - dy * dy).sqrt().round() as i32;
            let width = r.width - 2 * inset as u32;
            self.canvas
                .rect(Rect::new(r.x + inset, r.y + row, width, 1), color);
            self.canvas.rect(
                Rect::new(r.x + inset, r.y + height - 1 - row, width, 1),
                color,
            );
        }
    }

    fn text(&mut self, x: i32, baseline: i32, size: f32, color: Color, value: &str) {
        let mut cursor = self.layout.pixel(x) as f32;
        let baseline = self.layout.pixel(baseline);
        let px_size = size * self.layout.scale as f32;
        for glyph in value.chars() {
            let (metrics, mask) = self.font.rasterize(glyph, px_size);
            let r = Rect::new(
                cursor.round() as i32 + metrics.xmin,
                baseline - metrics.ymin - metrics.height as i32,
                metrics.width as u32,
                metrics.height as u32,
            );
            self.canvas
                .mask(r, color, &mask, metrics.width)
                .expect("font coverage dimensions");
            cursor += metrics.advance_width;
        }
    }

    fn text_centered(
        &mut self,
        center_x: i32,
        baseline: i32,
        size: f32,
        color: Color,
        value: &str,
    ) {
        let px_size = size * self.layout.scale as f32;
        let width_px: f32 = value
            .chars()
            .map(|ch| self.font.metrics(ch, px_size).advance_width)
            .sum();
        let start_logical =
            center_x - (f64::from(width_px) / (2.0 * self.layout.scale)).round() as i32;
        self.text(start_logical, baseline, size, color, value);
    }

    fn text_clipped(
        &mut self,
        x: i32,
        baseline: i32,
        max_logical_width: i32,
        size: f32,
        color: Color,
        value: &str,
    ) {
        if max_logical_width <= 0 {
            return;
        }
        let max_px = self.layout.pixel(max_logical_width) as f32;
        let px_size = size * self.layout.scale as f32;
        let ellipsis_w = self.font.metrics('…', px_size).advance_width;

        let mut total_w = 0.0f32;
        for ch in value.chars() {
            total_w += self.font.metrics(ch, px_size).advance_width;
        }
        if total_w <= max_px {
            self.text(x, baseline, size, color, value);
            return;
        }

        let mut clipped = String::new();
        let mut acc = 0.0f32;
        let limit = (max_px - ellipsis_w).max(0.0);
        for ch in value.chars() {
            let adv = self.font.metrics(ch, px_size).advance_width;
            if acc + adv > limit {
                break;
            }
            acc += adv;
            clipped.push(ch);
        }
        clipped.push('…');
        self.text(x, baseline, size, color, &clipped);
    }
}

fn load_font() -> Result<Vec<u8>, Box<dyn Error>> {
    if let Some(path) = std::env::var_os("AMEDE_FONT") {
        return Ok(std::fs::read(PathBuf::from(path))?);
    }
    for path in [
        "C:/Windows/Fonts/segoeui.ttf",
        "/usr/local/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/local/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/local/share/fonts/Liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            return Ok(bytes);
        }
    }
    Err("no UI font found; set AMEDE_FONT to a TrueType font with Cyrillic glyphs".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::IdlePolicy;

    fn test_scene(theme: Theme, now: Instant) -> Option<Scene> {
        let lock = LockScreen::with_config(now, IdlePolicy::default(), None, "test".to_owned(), 0);
        Scene::with_lock(theme, lock, now).ok()
    }

    #[test]
    fn capsule_design_renders_a_distinct_chrome() {
        let now = Instant::now();
        let Some(mut floating) = test_scene(Theme::Amaterasu, now) else {
            return;
        };
        let Some(mut capsule) = test_scene(Theme::Amaterasu, now) else {
            return;
        };
        capsule.design = Design::Capsule;
        let len = pixel_count(1100, 700).expect("valid preview size");
        let mut a = vec![0u32; len];
        let mut b = vec![0u32; len];
        floating
            .draw(1100, 700, &mut a, None, now)
            .expect("draw floating");
        capsule
            .draw(1100, 700, &mut b, None, now)
            .expect("draw capsule");
        assert_ne!(a, b);
        // The floating top-center island is gone in the capsule chrome,
        // and the capsule bar occupies the bottom center instead.
        let top_center = 30 * 1100 + 550;
        assert_ne!(b[top_center], a[top_center]);
        let bottom_center = (700 - 40) * 1100 + 300;
        assert_ne!(b[bottom_center], a[bottom_center]);
    }

    #[test]
    fn capsule_launcher_glyph_is_centered_at_fractional_scales() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Sakura, now) else {
            return;
        };
        scene.design = Design::Capsule;
        scene.launcher = true;
        for (width, height) in [(1100, 700), (1375, 875), (1920, 1080)] {
            let layout = Layout::new(width, height);
            let b = layout.rect(layout.capsule_button(0));
            let mut pixels = vec![0; pixel_count(width, height).unwrap()];
            scene.draw(width, height, &mut pixels, None, now).unwrap();
            let tile = |x: u32, y: u32| {
                pixels[((b.y as u32 + y) * width + b.x as u32 + x) as usize]
                    == scene.theme.palette().fg.xrgb()
            };
            assert!(tile(b.width / 3, b.height / 3));
            assert!(!tile(b.width / 2, b.height / 2));
            for y in 0..b.height {
                for x in 0..b.width {
                    assert_eq!(tile(x, y), tile(b.width - 1 - x, y));
                    assert_eq!(tile(x, y), tile(x, b.height - 1 - y));
                }
            }
        }
    }

    #[test]
    fn capsule_hit_idle_bar_buttons_and_zones() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Amaterasu, now) else {
            return;
        };
        scene.design = Design::Capsule;
        let layout = Layout::new(1100, 700);
        let hit_center = |rect: Rect| {
            layout.hit(
                f64::from(rect.x + rect.width as i32 / 2),
                f64::from(rect.y + rect.height as i32 / 2),
                &scene,
                now,
            )
        };
        assert_eq!(hit_center(layout.capsule_button(0)), Some(Action::Launcher));
        assert_eq!(hit_center(layout.capsule_button(1)), Some(Action::Terminal));
        assert_eq!(hit_center(layout.capsule_button(2)), Some(Action::Lock));
        assert_eq!(
            hit_center(layout.capsule_button(3)),
            Some(Action::PowerMenu)
        );
        assert_eq!(
            hit_center(layout.capsule_status_rect()),
            Some(Action::ControlCenter)
        );
        assert_eq!(
            hit_center(layout.capsule_bell_rect()),
            Some(Action::ToggleDnd)
        );
        let bar_edge = Rect::new(layout.capsule_bar().x + 2, layout.capsule_bar().y + 2, 4, 4);
        assert_eq!(hit_center(bar_edge), Some(Action::PopupSurface));
        assert_eq!(layout.hit(20.0, 20.0, &scene, now), None);
    }

    #[test]
    fn capsule_hit_expanded_panel_rows() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Amaterasu, now) else {
            return;
        };
        scene.design = Design::Capsule;
        scene.apps = crate::apps::DesktopApp::sample_list();
        let layout = Layout::new(1100, 700);
        let hit_at = |scene: &Scene, rect: Rect| {
            layout.hit(
                f64::from(rect.x + rect.width as i32 / 2),
                f64::from(rect.y + rect.height as i32 / 2),
                scene,
                now,
            )
        };

        scene.launcher = true;
        let rows = scene.capsule_panel_state(layout).unwrap().1;
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 0)),
            Some(Action::Terminal)
        );
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 2)),
            Some(Action::Lock)
        );
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 3)),
            Some(Action::LaunchApp(0))
        );
        scene.launcher = false;

        scene.control_center = true;
        let rows = scene.capsule_panel_state(layout).unwrap().1;
        let vol = layout.capsule_row(rows, 0);
        assert_eq!(
            hit_at(&scene, layout.capsule_row_plus(vol)),
            Some(Action::VolumeUp)
        );
        assert_eq!(
            hit_at(&scene, layout.capsule_row_minus(vol)),
            Some(Action::VolumeDown)
        );
        assert_eq!(hit_at(&scene, vol), Some(Action::Slider(Slider::Volume)));
        assert_eq!(
            hit_at(&scene, layout.mute_button()),
            Some(Action::ToggleMute)
        );
        let bri = layout.capsule_row(rows, 1);
        assert_eq!(
            hit_at(&scene, layout.capsule_row_minus(bri)),
            Some(Action::BrightnessDown)
        );
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 3)),
            Some(Action::ToggleDnd)
        );
        let themes = layout.capsule_row(rows, 4);
        assert_eq!(
            hit_at(&scene, layout.capsule_theme_chip(themes, 2)),
            Some(Action::Theme(Theme::Oled))
        );
        scene.control_center = false;

        scene.power_menu = true;
        let rows = scene.capsule_panel_state(layout).unwrap().1;
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 0)),
            Some(Action::Lock)
        );
        assert_eq!(
            hit_at(&scene, layout.capsule_row(rows, 4)),
            Some(Action::SystemPower(PowerAction::Shutdown))
        );
    }

    #[test]
    fn capsule_footer_stays_interactive_and_toasts_clear_the_panel() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Sakura, now) else {
            return;
        };
        scene.design = Design::Capsule;
        scene.apps = DesktopApp::sample_list()
            .into_iter()
            .cycle()
            .take(12)
            .collect();
        for _ in 0..4 {
            scene.notify("AmeOS", "test", Urgency::Normal, now);
        }
        for (w, h) in [(640, 420), (1100, 700), (1920, 1080)] {
            let layout = Layout::for_design(w, h, scene.design);
            for panel in [
                CapsuleKind::Launcher,
                CapsuleKind::Control,
                CapsuleKind::Power,
            ] {
                scene.close_popups();
                scene.launcher = panel == CapsuleKind::Launcher;
                scene.control_center = panel == CapsuleKind::Control;
                scene.power_menu = panel == CapsuleKind::Power;
                let hit = |r: Rect| {
                    let r = layout.rect(r);
                    layout.hit(
                        r.x as f64 + r.width as f64 / 2.0,
                        r.y as f64 + r.height as f64 / 2.0,
                        &scene,
                        now,
                    )
                };
                assert_eq!(hit(layout.capsule_button(0)), Some(Action::Launcher));
                assert_eq!(hit(layout.capsule_button(3)), Some(Action::PowerMenu));
                assert_eq!(
                    hit(layout.capsule_status_rect()),
                    Some(Action::ControlCenter)
                );
                let rows = scene.capsule_panel_state(layout).unwrap().1;
                let top = layout.capsule_panel(rows).0.y;
                assert!(scene.toast(layout, 0).height > 0);
                for (i, n) in scene.notifications.visible().into_iter().enumerate() {
                    let r = scene.toast(layout, i);
                    if r.height > 0 {
                        assert!(r.y + r.height as i32 <= top);
                        assert_eq!(hit(r), Some(Action::DismissNotification(n.id)));
                    }
                }
            }
        }
    }

    #[test]
    fn capsule_search_preserves_app_indices_across_pages() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Sakura, now) else {
            return;
        };
        scene.design = Design::Capsule;
        scene.launcher = true;
        let l = Layout::for_design(640, 420, scene.design);
        scene.apps = DesktopApp::sample_list()
            .into_iter()
            .cycle()
            .take(15)
            .collect();
        scene.search = Some("ФАЙЛЫ".into());
        assert_eq!(scene.selected_app(l), Some(Action::LaunchApp(1)));
        scene.navigate_apps(l, 1);
        assert_eq!(scene.selected_app(l), Some(Action::LaunchApp(4)));
        scene.navigate_apps(l, 1);
        assert_eq!(scene.selected_app(l), Some(Action::LaunchApp(7)));
        scene.scroll_apps(l, 100);
        assert_eq!(scene.app_page(l), (3, 2, 5));
        assert_eq!(scene.selected_app(l), Some(Action::LaunchApp(10)));
        scene.search = Some("absent-app".into());
        assert_eq!(scene.selected_app(l), None);
        scene.close_popups();
        assert_eq!(scene.app_page(l), (0, 2, 15));
    }

    #[test]
    fn capsule_slider_bounds_and_idle_rendering() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Sakura, now) else {
            return;
        };
        scene.design = Design::Capsule;
        let l = Layout::for_design(640, 420, scene.design);
        for slider in [Slider::Volume, Slider::Brightness] {
            let track = l.rect(l.slider_track(slider));
            assert_eq!(
                l.slider_value(slider, track.x as f64 + track.width as f64 / 2.0),
                50
            );
            assert_eq!(l.slider_value(slider, 9999.0), 100);
        }
        assert_eq!(l.slider_value(Slider::Brightness, -50.0), 5);
        assert_eq!(l.slider_value(Slider::Volume, -50.0), 0);
        let mut active = vec![0; 640 * 420];
        let mut other = active.clone();
        scene.draw(640, 420, &mut active, None, now).unwrap();
        scene
            .draw(640, 420, &mut other, None, now + Duration::from_secs(190))
            .unwrap();
        assert!(other[0] < active[0]);
        scene.lock.lock(now);
        scene.draw(640, 420, &mut other, None, now).unwrap();
        let mut expected = scene.background.clone();
        Canvas::new(&mut expected, 640, 420, 640)
            .unwrap()
            .rect(Rect::new(0, 0, 640, 420), scene.theme.palette().lock_veil);
        assert!(other[..640 * 60] == expected[..640 * 60]);
    }

    #[test]
    fn hit_blocks_desktop_surfaces_when_locked() {
        let now = Instant::now();
        let Some(mut scene) = test_scene(Theme::Oled, now) else {
            return;
        };
        let layout = Layout::new(1100, 700);

        // Unlocked: hitting Lock button and DND button works
        let lock_btn = layout.lock_button();
        assert_eq!(
            layout.hit(
                f64::from(lock_btn.x + 10),
                f64::from(lock_btn.y + 10),
                &scene,
                now
            ),
            Some(Action::Lock)
        );
        let dnd_btn = layout.dnd_button();
        assert_eq!(
            layout.hit(
                f64::from(dnd_btn.x + 10),
                f64::from(dnd_btn.y + 10),
                &scene,
                now
            ),
            Some(Action::ToggleDnd)
        );

        // Push a notification and verify clicking it yields DismissNotification
        let id = scene.notify("Test", "Body", Urgency::Normal, now);
        let toast = toast_rect(layout.width, 0);
        assert_eq!(
            layout.hit(
                f64::from(toast.x + 20),
                f64::from(toast.y + 20),
                &scene,
                now
            ),
            Some(Action::DismissNotification(id))
        );

        // Engage lock: top bar, dock, and notification hits must all return None
        scene.lock.lock(now);
        assert_eq!(
            layout.hit(
                f64::from(lock_btn.x + 10),
                f64::from(lock_btn.y + 10),
                &scene,
                now
            ),
            None
        );
        assert_eq!(
            layout.hit(
                f64::from(toast.x + 20),
                f64::from(toast.y + 20),
                &scene,
                now
            ),
            None
        );
        let dock0 = layout.dock_button(0);
        assert_eq!(
            layout.hit(
                f64::from(dock0.x + 10),
                f64::from(dock0.y + 10),
                &scene,
                now
            ),
            None
        );

        // Unlock button is hittable while locked (visible)
        let unlock = layout.unlock_button((0, 0));
        assert_eq!(
            layout.hit(
                f64::from(unlock.x + 20),
                f64::from(unlock.y + 20),
                &scene,
                now
            ),
            Some(Action::UnlockButton)
        );

        // Power menu items are blocked when locked and hittable when unlocked
        scene.power_menu = true;
        let logout_item = layout.power_menu_item(1);
        assert_eq!(
            layout.hit(
                f64::from(logout_item.x + 15),
                f64::from(logout_item.y + 15),
                &scene,
                now
            ),
            None
        );

        // Once OLED-blanked, even the Unlock button area is not hittable
        let t_blank = now + Duration::from_secs(crate::lock::DEFAULT_OLED_BLANK_SECS + 5);
        let shift = scene.lock.oled_shift(Theme::Oled, t_blank);
        let blank_unlock = layout.unlock_button(shift);
        assert_eq!(
            layout.hit(
                f64::from(blank_unlock.x + 20),
                f64::from(blank_unlock.y + 20),
                &scene,
                t_blank
            ),
            None
        );

        // Unlocked with power menu open -> clicking logout item yields SessionLogout,
        // and clicking the power menu header/padding consumes the click instead of
        // dismissing a notification toast underneath.
        assert_eq!(scene.lock.submit(now), crate::lock::UnlockResult::Unlocked);
        assert_eq!(
            layout.hit(
                f64::from(logout_item.x + 15),
                f64::from(logout_item.y + 15),
                &scene,
                now
            ),
            Some(Action::SessionLogout)
        );
        let menu_rect = layout.power_menu();
        assert_eq!(
            layout.hit(
                f64::from(menu_rect.x + 12),
                f64::from(menu_rect.y + 12),
                &scene,
                now
            ),
            Some(Action::PopupSurface)
        );

        // Control Center hit-testing and popup surface consumption
        scene.power_menu = false;
        let status_btn = layout.status_button();
        assert_eq!(
            layout.hit(
                f64::from(status_btn.x + 12),
                f64::from(status_btn.y + 12),
                &scene,
                now
            ),
            Some(Action::ControlCenter)
        );
        scene.control_center = true;
        let vol_up = layout.cc_vol_up();
        assert_eq!(
            layout.hit(
                f64::from(vol_up.x + 10),
                f64::from(vol_up.y + 10),
                &scene,
                now
            ),
            Some(Action::VolumeUp)
        );
        let cc_rect = layout.control_center();
        assert_eq!(
            layout.hit(
                f64::from(cc_rect.x + 12),
                f64::from(cc_rect.y + 12),
                &scene,
                now
            ),
            Some(Action::PopupSurface)
        );

        // Even if both popups were somehow open at once, Control Center (painted on top)
        // takes precedence over the underlying power menu so VolumeUp never triggers logout.
        scene.power_menu = true;
        assert_eq!(
            layout.hit(
                f64::from(vol_up.x + 10),
                f64::from(vol_up.y + 10),
                &scene,
                now
            ),
            Some(Action::VolumeUp)
        );
        let bright_up = layout.cc_bright_up();
        assert_eq!(
            layout.hit(
                f64::from(bright_up.x + 10),
                f64::from(bright_up.y + 10),
                &scene,
                now
            ),
            Some(Action::BrightnessUp)
        );

        // Launcher with discovered XDG desktop apps
        scene.close_popups();
        scene.apps = DesktopApp::sample_list();
        scene.launcher = true;
        let app0 = layout.launcher_app_item(scene.apps.len(), 0);
        assert_eq!(
            layout.hit(f64::from(app0.x + 12), f64::from(app0.y + 12), &scene, now),
            Some(Action::LaunchApp(0))
        );
    }

    #[test]
    fn oled_blanked_renders_nearly_all_black_pixels() {
        let t0 = Instant::now();
        let Some(mut scene) = test_scene(Theme::Oled, t0) else {
            return;
        };
        scene.lock.lock(t0);
        let t_blank = t0 + Duration::from_secs(crate::lock::DEFAULT_OLED_BLANK_SECS + 5);
        let mut pixels = vec![0x112233u32; 640 * 420];
        scene.draw(640, 420, &mut pixels, None, t_blank).unwrap();
        let black_count = pixels.iter().filter(|&&p| p == 0).count();
        // >98% of pixels should be pure black #000000 for OLED burn-in protection.
        assert!(black_count * 100 / pixels.len() >= 98);
    }

    #[test]
    fn tick_picks_up_external_theme_file_changes() {
        let t0 = Instant::now();
        let Some(mut scene) = test_scene(Theme::Amaterasu, t0) else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "amede-live-theme-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "Amaterasu\n").unwrap();
        scene.theme_file = Some(path.clone());
        scene.last_theme_file_value = Some(Theme::Amaterasu);

        // No change on disk yet -> theme stays Amaterasu.
        let t1 = t0 + SPOOL_POLL_INTERVAL + Duration::from_millis(50);
        let _ = scene.tick(t1);
        assert_eq!(scene.theme, Theme::Amaterasu);

        // Simulate `ame-theme sakura` writing the persisted theme file.
        std::fs::write(&path, "Sakura\n").unwrap();
        let t2 = t1 + SPOOL_POLL_INTERVAL + Duration::from_millis(50);
        assert!(scene.tick(t2));
        assert_eq!(scene.theme, Theme::Sakura);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn tick_emits_idle_terminal_notice_once() {
        let t0 = Instant::now();
        let Some(mut scene) = test_scene(Theme::Amaterasu, t0) else {
            return;
        };
        let t_dim = t0 + Duration::from_secs(crate::lock::DEFAULT_IDLE_DIM_SECS + 5);

        let _ = scene.tick(t_dim);
        assert!(scene.notifications.visible().is_empty());

        scene.record_activity(t_dim);
        scene.open_terminals.store(1, Ordering::Relaxed);
        let t_dim2 = t_dim + Duration::from_secs(crate::lock::DEFAULT_IDLE_DIM_SECS + 5);
        assert!(scene.tick(t_dim2));
        let vis = scene.notifications.visible();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].body, IDLE_TERM_NOTICE);

        let _ = scene.tick(t_dim2 + Duration::from_secs(1));
        assert_eq!(scene.notifications.visible().len(), 1);
    }
}
