// SPDX-License-Identifier: BSD-2-Clause
use crate::{
    apps::DesktopApp,
    lock::{IdleState, UnlockResult},
    notifications::Urgency,
    scene::{pixel_count, Action, Design, Layout, PowerAction, Scene, Slider, Theme},
    status::{self, MixerDevice},
};
use std::{
    error::Error,
    num::NonZeroU32,
    process::Command,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, Modifiers, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

pub fn run(scene: Scene) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    let mut app = Desktop {
        scene,
        view: None,
        pointer: None,
        modifiers: Modifiers::default(),
        pending_suspend: false,
        should_exit: false,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

struct Desktop {
    scene: Scene,
    view: Option<View>,
    pointer: Option<PhysicalPosition<f64>>,
    modifiers: Modifiers,
    pending_suspend: bool,
    should_exit: bool,
    error: Option<Box<dyn Error>>,
}

struct View {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

impl View {
    fn new(event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>> {
        let windowed = std::env::var_os("AMEDE_WINDOWED").is_some();
        let mut attrs = Window::default_attributes()
            .with_title("AmeDE")
            .with_inner_size(LogicalSize::new(1100.0, 700.0))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0));
        if !windowed {
            attrs = attrs.with_decorations(false).with_maximized(true);
        }
        let window = Rc::new(event_loop.create_window(attrs)?);
        let context = softbuffer::Context::new(Rc::clone(&window))?;
        let surface = softbuffer::Surface::new(&context, Rc::clone(&window))?;
        window.request_redraw();
        Ok(Self { window, surface })
    }

    fn action_at(
        &self,
        pointer: Option<PhysicalPosition<f64>>,
        scene: &Scene,
        now: Instant,
    ) -> Option<Action> {
        let point = pointer?;
        let size = self.window.inner_size();
        pixel_count(size.width, size.height).ok()?;
        Layout::for_design(size.width, size.height, scene.design).hit(point.x, point.y, scene, now)
    }

    fn redraw(
        &mut self,
        scene: &mut Scene,
        pointer: Option<PhysicalPosition<f64>>,
    ) -> Result<(), Box<dyn Error>> {
        let size = self.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        pixel_count(size.width, size.height)?;
        let now = Instant::now();
        let hover = self.action_at(pointer, scene, now);
        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        scene.draw(size.width, size.height, &mut buffer, hover, now)?;
        self.window.pre_present_notify();
        buffer.present()?;
        if scene.animating(now) {
            self.window.request_redraw();
        }
        Ok(())
    }
}

impl Desktop {
    fn layout(&self) -> Option<Layout> {
        let size = self.view.as_ref()?.window.inner_size();
        pixel_count(size.width, size.height).ok()?;
        Some(Layout::for_design(
            size.width,
            size.height,
            self.scene.design,
        ))
    }

    fn update_drag(&mut self, slider: Slider) {
        if let (Some(layout), Some(pointer)) = (self.layout(), self.pointer) {
            self.scene.drag = Some((slider, layout.slider_value(slider, pointer.x)));
            self.request_redraw();
        }
    }

    fn finish_drag(&mut self, now: Instant) {
        let Some((slider, value)) = self.scene.drag.take() else {
            return;
        };
        if self.scene.lock.is_locked() || !self.scene.control_center {
            return;
        }
        // Commit once on release so mouse motion never spawns mixer processes.
        let st = &mut self.scene.status.current;
        let ok = match slider {
            Slider::Volume => {
                let device = st.audio.as_ref().map_or(MixerDevice::Vol, |a| a.device);
                status::set_volume_percent(value, device).map(|audio| st.audio = Some(audio))
            }
            Slider::Brightness => {
                status::set_brightness_percent(value).map(|level| st.brightness = Some(level))
            }
        };
        if ok.is_none() {
            self.scene.notify(
                "Центр управления",
                "Не удалось изменить уровень",
                Urgency::Normal,
                now,
            );
        }
        self.request_redraw();
    }

    fn request_redraw(&self) {
        if let Some(view) = &self.view {
            view.window.request_redraw();
        }
    }

    fn activate(&mut self, action: Option<Action>, now: Instant) {
        if self.scene.lock.is_locked() {
            if action == Some(Action::UnlockButton) {
                let _ = self.scene.lock.submit(now);
                self.request_redraw();
            }
            return;
        }

        let was_open = self.scene.launcher || self.scene.power_menu || self.scene.control_center;
        match action {
            Some(Action::Slider(slider)) => self.update_drag(slider),
            Some(Action::Search) => {
                self.scene.search.get_or_insert_with(String::new);
            }
            Some(Action::Theme(theme)) => {
                self.scene.close_popups();
                self.scene.theme = theme;
                if crate::config::save_and_sync_theme(theme) {
                    self.scene.record_synced_theme(theme);
                }
                self.scene.notify(
                    "Тема",
                    format!("Выбрана тема {} (AmeDE, foot, Wayfire)", theme.name()),
                    Urgency::Low,
                    now,
                );
            }
            Some(Action::Launcher) => {
                let open = !self.scene.launcher;
                self.scene.close_popups();
                self.scene.launcher = open;
            }
            Some(Action::PowerMenu) => {
                let open = !self.scene.power_menu;
                self.scene.close_popups();
                self.scene.power_menu = open;
            }
            Some(Action::ControlCenter) => {
                let open = !self.scene.control_center;
                self.scene.close_popups();
                self.scene.control_center = open;
            }
            Some(Action::VolumeDown) => {
                self.handle_volume_step(-5, now);
                return;
            }
            Some(Action::VolumeUp) => {
                self.handle_volume_step(5, now);
                return;
            }
            Some(Action::ToggleMute) => {
                let device = self
                    .scene
                    .status
                    .current
                    .audio
                    .as_ref()
                    .map_or(MixerDevice::Vol, |a| a.device);
                if let Some(audio) = status::toggle_mute(device) {
                    let msg = if audio.muted {
                        "Звук отключён".to_owned()
                    } else {
                        format!("Громкость: {}%", audio.percent)
                    };
                    self.scene.status.current.audio = Some(audio);
                    self.scene.notify("Звук", msg, Urgency::Low, now);
                }
            }
            Some(Action::BrightnessDown) => {
                self.handle_brightness_step(-10, now);
                return;
            }
            Some(Action::BrightnessUp) => {
                self.handle_brightness_step(10, now);
                return;
            }
            Some(Action::LaunchApp(idx)) => {
                let app = self.scene.apps.get(idx).cloned();
                self.scene.close_popups();
                if let Some(app) = app {
                    if let Err(error) = launch_desktop_app(&app, &self.scene.open_terminals) {
                        eprintln!("AmeDE: launch {}: {error}", app.id);
                        self.scene.notify(
                            &app.name,
                            "Не удалось запустить приложение",
                            Urgency::Critical,
                            now,
                        );
                    }
                }
            }
            Some(Action::Terminal) => {
                self.scene.close_popups();
                if let Err(error) = launch_terminal(&self.scene.open_terminals) {
                    eprintln!("AmeDE: terminal: {error}");
                    self.scene.notify(
                        "Терминал",
                        "Не удалось запустить терминал",
                        Urgency::Critical,
                        now,
                    );
                }
            }
            Some(Action::TestNotification) => {
                self.scene.close_popups();
                self.scene.notify(
                    "AmeDE",
                    "Система уведомлений работает (нажмите, чтобы скрыть)",
                    Urgency::Normal,
                    now,
                );
            }
            Some(Action::ToggleDnd) => {
                self.scene.close_popups();
                let enabled = self.scene.notifications.toggle_do_not_disturb();
                if !enabled {
                    self.scene.notify(
                        "Уведомления",
                        "Режим «Не беспокоить» отключён",
                        Urgency::Low,
                        now,
                    );
                }
            }
            Some(Action::Lock) => {
                self.scene.close_popups();
                self.scene.lock.lock(now);
            }
            Some(Action::SessionLogout) => {
                self.scene.close_popups();
                terminate_wayfire_session();
                self.should_exit = true;
                return;
            }
            Some(Action::SystemPower(power)) => {
                self.handle_system_power(power, now);
            }
            Some(Action::PopupSurface) => return,
            Some(Action::DismissNotification(id)) => {
                self.scene.notifications.dismiss(id);
            }
            Some(Action::UnlockButton) => {}
            None => {
                if self.scene.launcher || self.scene.power_menu || self.scene.control_center {
                    self.scene.close_popups();
                    self.request_redraw();
                }
                return;
            }
        }
        if !was_open
            && self.scene.design == Design::Capsule
            && (self.scene.launcher || self.scene.power_menu || self.scene.control_center)
        {
            self.scene.opened_at = Some(now);
        }
        self.request_redraw();
    }

    fn handle_system_power(&mut self, power: PowerAction, now: Instant) {
        match power {
            PowerAction::Suspend => {
                self.scene.close_popups();
                self.scene.lock.lock(now);
                // Defer acpiconf until RedrawRequested has presented the locked frame.
                self.pending_suspend = true;
            }
            PowerAction::Reboot | PowerAction::Shutdown => {
                if self.scene.pending_power != Some(power) {
                    self.scene.pending_power = Some(power);
                    return;
                }
                self.scene.close_popups();
                if let Err(error) = run_system_power(power) {
                    eprintln!("AmeDE: power action failed: {error}");
                    let label = match power {
                        PowerAction::Reboot => "Не удалось выполнить перезагрузку",
                        PowerAction::Shutdown => "Не удалось выключить систему",
                        PowerAction::Suspend => unreachable!(),
                    };
                    self.scene.notify("Питание", label, Urgency::Critical, now);
                }
            }
        }
    }

    fn handle_volume_step(&mut self, delta: i8, now: Instant) {
        let device = self
            .scene
            .status
            .current
            .audio
            .as_ref()
            .map_or(MixerDevice::Vol, |a| a.device);
        if let Some(audio) = status::adjust_volume(delta, device) {
            let msg = if audio.muted {
                format!("Громкость: {}% (без звука)", audio.percent)
            } else {
                format!("Громкость: {}%", audio.percent)
            };
            self.scene.status.current.audio = Some(audio);
            self.scene.notify("Звук", msg, Urgency::Low, now);
            self.request_redraw();
        }
    }

    fn handle_brightness_step(&mut self, delta: i8, now: Instant) {
        if let Some(level) = status::adjust_brightness(delta) {
            self.scene.status.current.brightness = Some(level);
            self.scene.notify(
                "Яркость",
                format!("Яркость экрана: {level}%"),
                Urgency::Low,
                now,
            );
            self.request_redraw();
        }
    }

    fn handle_escape(&mut self) {
        if self.scene.search.take().is_some() {
            self.scene.app_offset = 0;
            self.scene.app_selection = None;
            self.request_redraw();
        } else if self.scene.power_menu || self.scene.control_center || self.scene.launcher {
            self.scene.close_popups();
            self.request_redraw();
        } else if self.scene.notifications.dismiss_latest() {
            self.request_redraw();
        }
    }

    fn launcher_key(&mut self, key: &Key, now: Instant) -> bool {
        if !self.scene.launcher || self.scene.design != Design::Capsule {
            return false;
        }
        let Some(layout) = self.layout() else {
            return false;
        };
        let mods = self.modifiers.state();
        match key.as_ref() {
            Key::Named(NamedKey::ArrowUp) => self.scene.navigate_apps(layout, -1),
            Key::Named(NamedKey::ArrowDown) => self.scene.navigate_apps(layout, 1),
            Key::Named(NamedKey::Escape) => return false,
            Key::Character("/") if self.scene.search.is_none() => {
                self.scene.search = Some(String::new())
            }
            Key::Character("f" | "F") if mods.control_key() => {
                self.scene.search = Some(String::new());
                self.scene.app_offset = 0;
                self.scene.app_selection = None;
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(action) = self.scene.selected_app(layout) {
                    self.activate(Some(action), now);
                }
            }
            _ if self.scene.search.is_none() => return false,
            _ => {
                let query = self.scene.search.as_mut().unwrap();
                match key.as_ref() {
                    Key::Named(NamedKey::Backspace) => {
                        query.pop();
                    }
                    Key::Named(NamedKey::Space) if query.chars().count() < 64 => query.push(' '),
                    Key::Character(s)
                        if !mods.control_key() && !mods.super_key() && !mods.alt_key() =>
                    {
                        let left = 64usize.saturating_sub(query.chars().count());
                        query.extend(s.chars().filter(|ch| !ch.is_control()).take(left));
                    }
                    _ => return true,
                }
                self.scene.app_offset = 0;
                self.scene.app_selection = None;
            }
        }
        self.request_redraw();
        true
    }

    fn handle_locked_key(&mut self, key: &Key, repeat: bool, now: Instant) {
        let mut redraw = false;
        match key.as_ref() {
            Key::Named(NamedKey::Enter) if !repeat => {
                if self.scene.lock.submit(now) == UnlockResult::Unlocked {
                    self.scene.record_activity(now);
                }
                redraw = true;
            }
            Key::Named(NamedKey::Space) if !self.scene.lock.requires_passcode() => {
                if !repeat {
                    if self.scene.lock.submit(now) == UnlockResult::Unlocked {
                        self.scene.record_activity(now);
                    }
                    redraw = true;
                }
            }
            Key::Named(NamedKey::Space) => {
                redraw = self.scene.lock.push_char(' ', now);
            }
            Key::Named(NamedKey::Backspace) => {
                redraw = self.scene.lock.backspace(now);
            }
            Key::Named(NamedKey::Escape) if !repeat => {
                self.scene.lock.clear_input();
                redraw = true;
            }
            Key::Character(text) => {
                let state = self.modifiers.state();
                if !state.control_key() && !state.alt_key() && !state.super_key() {
                    for ch in text.chars() {
                        redraw |= self.scene.lock.push_char(ch, now);
                    }
                }
            }
            _ => {}
        }
        if redraw {
            self.request_redraw();
        }
    }
}

impl ApplicationHandler for Desktop {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_none() {
            match View::new(event_loop) {
                Ok(view) => self.view = Some(view),
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.scene.tick(now) {
            self.request_redraw();
        }
        match self.scene.next_deadline(now) {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.view.as_ref().is_none_or(|v| v.window.id() != id) {
            return;
        }
        let now = Instant::now();
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(new_mods) => self.modifiers = new_mods,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let mut presented = false;
                if let Some(view) = &mut self.view {
                    match view.redraw(&mut self.scene, self.pointer) {
                        Ok(()) => presented = true,
                        Err(error) => {
                            self.error = Some(error);
                            event_loop.exit();
                        }
                    }
                }
                if presented && self.pending_suspend {
                    self.pending_suspend = false;
                    if let Err(error) = run_system_power(PowerAction::Suspend) {
                        eprintln!("AmeDE: suspend: {error}");
                        let now = Instant::now();
                        self.scene
                            .lock
                            .set_status_message("Не удалось перевести систему в сон");
                        self.scene.notify(
                            "Питание",
                            "Не удалось перевести систему в режим сна",
                            Urgency::Critical,
                            now,
                        );
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.scene.check_overdue_lock(now) {
                    self.pointer = Some(position);
                    self.request_redraw();
                    return;
                }
                let previous = self
                    .view
                    .as_ref()
                    .and_then(|v| v.action_at(self.pointer, &self.scene, now));
                self.pointer = Some(position);
                let woke = self.scene.record_activity(now);
                if let Some((slider, _)) = self.scene.drag {
                    self.update_drag(slider);
                    return;
                }
                let current = self
                    .view
                    .as_ref()
                    .and_then(|v| v.action_at(self.pointer, &self.scene, now));
                if woke || previous != current {
                    self.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                self.request_redraw();
            }
            WindowEvent::Focused(false) => {
                self.scene.drag = None;
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if self.scene.check_overdue_lock(now) {
                    self.request_redraw();
                    return;
                }
                self.finish_drag(now);
            }
            WindowEvent::MouseWheel { delta, .. }
                if self.scene.launcher && self.scene.design == Design::Capsule =>
            {
                if self.scene.check_overdue_lock(now) {
                    self.request_redraw();
                    return;
                }
                if self.scene.lock.is_locked() {
                    return;
                }
                self.scene.record_activity(now);
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(pos) => pos.y,
                };
                if let Some(layout) = self.layout() {
                    if dy != 0.0 {
                        self.scene.scroll_apps(layout, -dy.signum() as isize);
                    }
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if self.scene.check_overdue_lock(now) {
                    self.request_redraw();
                    return;
                }
                let was_oled_blanked =
                    self.scene.lock.idle_state(self.scene.theme, now) == IdleState::OledBlanked;
                let woke = self.scene.record_activity(now);
                if was_oled_blanked {
                    self.request_redraw();
                    return;
                }
                let action = self
                    .view
                    .as_ref()
                    .and_then(|v| v.action_at(self.pointer, &self.scene, now));
                self.activate(action, now);
                if self.should_exit {
                    event_loop.exit();
                    return;
                }
                if woke {
                    self.request_redraw();
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if !is_synthetic && event.state == ElementState::Pressed => {
                if self.scene.check_overdue_lock(now) {
                    self.request_redraw();
                    return;
                }
                let was_oled_blanked =
                    self.scene.lock.idle_state(self.scene.theme, now) == IdleState::OledBlanked;
                let woke = self.scene.record_activity(now);
                if was_oled_blanked {
                    self.request_redraw();
                    return;
                }
                if self.scene.lock.is_locked() {
                    if woke {
                        self.request_redraw();
                    }
                    self.handle_locked_key(&event.logical_key, event.repeat, now);
                } else {
                    if woke {
                        self.request_redraw();
                    }
                    if self.launcher_key(&event.logical_key, now) {
                        return;
                    }
                    if !event.repeat {
                        match event.logical_key.as_ref() {
                            Key::Named(NamedKey::Escape) => self.handle_escape(),
                            Key::Named(NamedKey::F2) => self.activate(Some(Action::Launcher), now),
                            Key::Named(NamedKey::AudioVolumeMute) => {
                                self.activate(Some(Action::ToggleMute), now)
                            }
                            Key::Named(NamedKey::AudioVolumeUp) => self.handle_volume_step(5, now),
                            Key::Named(NamedKey::AudioVolumeDown) => {
                                self.handle_volume_step(-5, now)
                            }
                            Key::Named(NamedKey::BrightnessUp) => {
                                self.handle_brightness_step(10, now)
                            }
                            Key::Named(NamedKey::BrightnessDown) => {
                                self.handle_brightness_step(-10, now)
                            }
                            Key::Character("1") => {
                                self.activate(Some(Action::Theme(Theme::Amaterasu)), now)
                            }
                            Key::Character("2") => {
                                self.activate(Some(Action::Theme(Theme::Sakura)), now)
                            }
                            Key::Character("3") => {
                                self.activate(Some(Action::Theme(Theme::Oled)), now)
                            }
                            Key::Character("t" | "T") => self.activate(Some(Action::Terminal), now),
                            Key::Character("c" | "C") => {
                                self.activate(Some(Action::ControlCenter), now)
                            }
                            Key::Character("l" | "L") => self.activate(Some(Action::Lock), now),
                            Key::Character("d" | "D") => {
                                self.activate(Some(Action::ToggleDnd), now)
                            }
                            Key::Character("n" | "N") => {
                                self.activate(Some(Action::TestNotification), now)
                            }
                            Key::Character("q" | "Q") if self.scene.power_menu => {
                                self.activate(Some(Action::SessionLogout), now)
                            }
                            _ => {}
                        }
                        if self.should_exit {
                            event_loop.exit();
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn terminate_wayfire_session() {
    #[cfg(unix)]
    if let Ok(raw) = std::env::var("AMEDE_SESSION_PID") {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if pid > 1 {
                let _ = Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .env_remove("AMEDE_LOCK_PASSCODE")
                    .status();
            }
        }
    }
}

fn run_system_power(action: PowerAction) -> std::io::Result<()> {
    #[cfg(target_os = "freebsd")]
    {
        let (program, args): (&str, &[&str]) = match action {
            PowerAction::Suspend => ("acpiconf", &["-s", "3"]),
            PowerAction::Reboot => ("shutdown", &["-r", "now"]),
            PowerAction::Shutdown => ("shutdown", &["-p", "now"]),
        };
        let status = Command::new(program)
            .args(args)
            .env_remove("AMEDE_LOCK_PASSCODE")
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "{program} exited with {status}"
            )))
        }
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        let _ = action;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "system power actions require FreeBSD",
        ))
    }
}

fn launch_desktop_app(app: &DesktopApp, open_terminals: &Arc<AtomicUsize>) -> std::io::Result<()> {
    let Some((program, args)) = app.exec.split_first() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "empty desktop entry Exec",
        ));
    };
    let mut command = if app.terminal {
        let default = if cfg!(windows) {
            "cmd.exe"
        } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "foot"
        } else {
            "xterm"
        };
        let terminal = std::env::var_os("AMEDE_TERMINAL")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.into());
        let mut cmd = Command::new(terminal);
        if cfg!(windows) {
            cmd.arg("/C").arg(program).args(args);
        } else {
            cmd.arg("-e").arg(program).args(args);
        }
        cmd
    } else {
        let mut cmd = Command::new(program);
        cmd.args(args);
        cmd
    };
    command.env_remove("AMEDE_LOCK_PASSCODE");
    let mut child = command.spawn()?;
    let tracked = if app.terminal {
        open_terminals.fetch_add(1, Ordering::Relaxed);
        Some(Arc::clone(open_terminals))
    } else {
        None
    };
    std::thread::spawn(move || {
        let _ = child.wait();
        if let Some(counter) = tracked {
            counter.fetch_sub(1, Ordering::Relaxed);
        }
    });
    Ok(())
}

fn launch_terminal(open_terminals: &Arc<AtomicUsize>) -> std::io::Result<()> {
    let default = if cfg!(windows) {
        "cmd.exe"
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "foot"
    } else {
        "xterm"
    };
    let terminal = std::env::var_os("AMEDE_TERMINAL")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.into());
    let mut command = Command::new(terminal);
    command.env_remove("AMEDE_LOCK_PASSCODE");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x10); // CREATE_NEW_CONSOLE
    }
    let mut child = command.spawn()?;
    open_terminals.fetch_add(1, Ordering::Relaxed);
    let counter = Arc::clone(open_terminals);
    std::thread::spawn(move || {
        let _ = child.wait();
        counter.fetch_sub(1, Ordering::Relaxed);
    });
    Ok(())
}
