//! The CPUI application state, event loop integration and background messaging.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Appearance, Color, Locale, Options, Style, Theme, Ui, Waker, Window};
use cpui_desktop::{SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
use cpui_notify::{Notification, Notifications};
use softether_tray_lib::accounts::AccountInput;
use softether_tray_lib::client_dir::ClientCandidate;
use softether_tray_lib::settings::Settings;
use softether_tray_lib::softether::DiagResult;
use softether_tray_lib::vpn::Overview;

use super::model;
use super::ops::{self, Action, AccountGroup, AccountSource, Msg, NicAction, RouteReport};
use super::strings::{fmt, t};
use super::theme;

pub static TERMINATION_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Profiles,
    Diag,
    Client,
    Nic,
    Routes,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoState {
    Idle,
    Saving,
    Saved,
    Blocked,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    Success,
    Danger,
}

#[derive(Debug, Clone)]
pub struct ToastSpec {
    pub text: String,
    pub tone: ToastTone,
}

#[derive(Debug, Clone)]
pub enum Modal {
    QuitConfirm,
    DeleteAccount { name: String },
    DeleteNic { name: String },
    SwitchClient {
        dir: String,
        source: String,
        connect_name: Option<String>,
    },
    AccountEdit,
    NicName {
        return_to_account: bool,
    },
}

#[derive(Debug, Clone)]
pub struct AccountForm {
    pub editing: Option<String>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub hub: String,
    pub user: String,
    pub nic: String,
    pub password: String,
    pub encrypted: bool,
    pub no_udp_accel: bool,
    pub compress: bool,
    pub max_tcp: u16,
    pub initial_no_udp: bool,
}

impl Default for AccountForm {
    fn default() -> Self {
        AccountForm {
            editing: None,
            name: String::new(),
            host: String::new(),
            port: 12443,
            hub: String::new(),
            user: String::new(),
            nic: String::new(),
            password: String::new(),
            encrypted: true,
            no_udp_accel: true,
            compress: false,
            max_tcp: 1,
            initial_no_udp: false,
        }
    }
}

impl AccountForm {
    pub fn input(&self) -> AccountInput {
        AccountInput {
            name: self.name.trim().to_owned(),
            host: self.host.trim().to_owned(),
            port: self.port,
            hub: self.hub.trim().to_owned(),
            user: self.user.trim().to_owned(),
            nic: self.nic.trim().to_owned(),
            password: self.password.clone(),
            encrypted: self.encrypted,
            no_udp_accel: self.no_udp_accel,
            compress: self.compress,
            max_tcp: self.max_tcp,
            half_connection: false,
        }
    }

    pub fn can_save(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.host.trim().is_empty()
            && !self.hub.trim().is_empty()
            && !self.user.trim().is_empty()
            && self.port > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TraySignature {
    english: bool,
    service_running: bool,
    connected_name: Option<String>,
    items: Vec<(String, bool)>,
}

pub struct TrayApp {
    pub instance: Option<SingleInstance>,
    pub tx: ops::Sender,
    pub rx: Receiver<Msg>,
    pub waker: Option<Waker>,
    pub shared_settings: Arc<Mutex<Settings>>,
    pub settings: Settings,
    pub settings_dirty: bool,
    pub settings_dirty_at: Option<Instant>,
    pub settings_saving: bool,
    pub settings_generation: u64,
    pub saved_generation: u64,
    pub auto_state: AutoState,
    pub auto_error: Option<String>,
    pub auto_block_reason: Option<String>,
    pub auto_saved_at: Option<Instant>,
    pub overview: Option<Overview>,
    pub overview_error: Option<String>,
    pub refreshing: bool,
    /// True while the launch-time `start_client_on_launch` job is still running.
    pub service_starting: bool,
    /// Two-phase flag forcing a full repaint after an existing window is shown
    /// again: X11 drops the window pixels on unmap, while CPUI assumes its last
    /// presented frame is retained and skips repainting when nothing changed.
    show_repaint: u8,
    /// `ui.elapsed()` of the last frame `ui()` ran in, to detect frame boundaries
    /// across CPUI's multiple passes within one frame.
    repaint_frame: Option<Duration>,
    pub manual_refresh_announce: bool,
    pub busy: Option<String>,
    pub busy_text: Option<String>,
    pub page: Page,
    pub selected_account: String,
    pub rates: Vec<(f32, f32)>,
    pub rate_prev: Option<(Instant, u64, u64)>,
    pub rate_session: Option<String>,
    pub other_source: Option<AccountSource>,
    source_query_key: Option<(bool, Option<String>, Option<String>, usize)>,
    pub diag_target: String,
    pub diag_target_initialized: bool,
    pub diag_count: u32,
    pub diag_running: bool,
    pub diag_results: Vec<DiagResult>,
    pub diag_error: Option<String>,
    pub diag_auto_target: String,
    pub groups: Vec<AccountGroup>,
    pub groups_loaded: bool,
    pub groups_loading: bool,
    pub candidates: Vec<ClientCandidate>,
    pub scanning: bool,
    pub scan_error: Option<String>,
    scan_announce: bool,
    pub custom_check: Option<ClientCandidate>,
    pub custom_checking: bool,
    pub client_dir_input: String,
    pub nic_pending: Option<String>,
    pub nic_name_input: String,
    pub new_subnet: String,
    pub subnet_error: Option<String>,
    pub pending_remove_subnet: Option<String>,
    pub pending_remove_at: Option<Instant>,
    pub route_report: Option<RouteReport>,
    pub route_error: Option<String>,
    pub routes_running: bool,
    pub autostart: bool,
    pub autostart_loaded: bool,
    pub autostart_error: Option<String>,
    pub modal: Option<Modal>,
    pub modal_just_opened: bool,
    pub account: AccountForm,
    pub account_loading: bool,
    pub account_saving: bool,
    pub pending_toasts: Vec<ToastSpec>,
    pub tray: Option<Tray>,
    tray_tried: bool,
    tray_signature: Option<TraySignature>,
    pub notifications: Option<Notifications>,
    pub hide_requested: bool,
    pub quit_requested: bool,
    pub shutdown_started: bool,
    started: bool,
    pub version: String,
}

impl TrayApp {
    pub fn new(settings: Settings, instance: Option<SingleInstance>, _hidden_launch: bool) -> TrayApp {
        let (tx, rx) = mpsc::channel();
        let shared_settings = Arc::new(Mutex::new(settings.clone()));
        TrayApp {
            instance,
            tx,
            rx,
            waker: None,
            shared_settings,
            settings,
            settings_dirty: false,
            settings_dirty_at: None,
            settings_saving: false,
            settings_generation: 0,
            saved_generation: 0,
            auto_state: AutoState::Idle,
            auto_error: None,
            auto_block_reason: None,
            auto_saved_at: None,
            overview: None,
            overview_error: None,
            refreshing: false,
            service_starting: false,
            show_repaint: 0,
            repaint_frame: None,
            manual_refresh_announce: false,
            busy: None,
            busy_text: None,
            page: Page::Overview,
            selected_account: String::new(),
            rates: Vec::new(),
            rate_prev: None,
            rate_session: None,
            other_source: None,
            source_query_key: None,
            diag_target: String::new(),
            diag_target_initialized: false,
            diag_count: 20,
            diag_running: false,
            diag_results: Vec::new(),
            diag_error: None,
            diag_auto_target: String::new(),
            groups: Vec::new(),
            groups_loaded: false,
            groups_loading: false,
            candidates: Vec::new(),
            scanning: false,
            scan_error: None,
            scan_announce: false,
            custom_check: None,
            custom_checking: false,
            client_dir_input: String::new(),
            nic_pending: None,
            nic_name_input: String::new(),
            new_subnet: String::new(),
            subnet_error: None,
            pending_remove_subnet: None,
            pending_remove_at: None,
            route_report: None,
            route_error: None,
            routes_running: false,
            autostart: false,
            autostart_loaded: false,
            autostart_error: None,
            modal: None,
            modal_just_opened: false,
            account: AccountForm::default(),
            account_loading: false,
            account_saving: false,
            pending_toasts: Vec::new(),
            tray: None,
            tray_tried: false,
            tray_signature: None,
            notifications: None,
            hide_requested: false,
            quit_requested: false,
            shutdown_started: false,
            started: false,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    pub fn is_en(&self) -> bool {
        self.settings.locale.eq_ignore_ascii_case("en")
    }

    /// The launch-time service start is still in flight and the service has not
    /// been observed running yet. Pages use this to show a starting state instead
    /// of flashing "service not running" / "no profiles" on the first screen.
    pub fn is_service_starting(&self) -> bool {
        self.service_starting
            && !self
                .overview
                .as_ref()
                .is_some_and(|overview| overview.service_running)
    }

    pub fn toast(&mut self, text: impl Into<String>, tone: ToastTone) {
        self.pending_toasts.push(ToastSpec {
            text: text.into(),
            tone,
        });
    }

    pub fn toast_ok(&mut self, text: impl Into<String>) {
        self.toast(text, ToastTone::Success);
    }

    pub fn toast_error(&mut self, text: impl Into<String>) {
        self.toast(text, ToastTone::Danger);
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_generation += 1;
        self.settings_dirty = true;
        self.settings_dirty_at = Some(Instant::now());
        self.auto_state = AutoState::Idle;
        self.auto_error = None;
        self.auto_block_reason = None;
    }

    pub fn write_shared_settings(&self) {
        if let Ok(mut guard) = self.shared_settings.lock() {
            *guard = self.settings.clone();
        }
    }

    pub fn edit_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.mark_settings_dirty();
    }

    pub(crate) fn spawn<F>(&self, job: F)
    where
        F: FnOnce() -> Msg + Send + 'static,
    {
        if let Some(waker) = &self.waker {
            ops::spawn_job(waker.clone(), self.tx.clone(), job);
        }
    }

    pub fn spawn_action(&mut self, action: Action) {
        if self.busy.is_some() {
            self.report_error(
                softether_tray_lib::i18n::tr("操作未执行", "Action skipped"),
                t("common.busy"),
            );
            return;
        }
        let settings = self.settings.clone();
        let waker = self.waker.clone();
        let tx = self.tx.clone();
        let (key, text) = match &action {
            Action::Connect { name } => (format!("connect:{name}"), t("common.connecting").to_owned()),
            Action::Disconnect { name } => (
                format!("disconnect:{name}"),
                t("common.disconnecting").to_owned(),
            ),
        };
        self.busy = Some(key);
        self.busy_text = Some(text);
        if let Some(waker) = waker {
            ops::spawn_job(waker, tx, move || {
                let result = match &action {
                    Action::Connect { name } => ops::begin_operation().and_then(|_| ops::do_connect(&settings, name)),
                    Action::Disconnect { name } => {
                        ops::begin_operation().and_then(|_| ops::do_disconnect(&settings, name))
                    }
                };
                Msg::ActionDone { action, result }
            });
        }
    }

    pub fn spawn_service(&mut self, start: bool) {
        if self.busy.is_some() {
            self.report_error(
                softether_tray_lib::i18n::tr("操作未执行", "Action skipped"),
                t("common.busy"),
            );
            return;
        }
        let settings = self.settings.clone();
        let waker = self.waker.clone();
        let tx = self.tx.clone();
        self.busy = Some("service".into());
        self.busy_text = Some(
            if start {
                t("overview.startTakesLong")
            } else {
                t("overview.stopTakesLong")
            }
            .to_owned(),
        );
        if let Some(waker) = waker {
            ops::spawn_job(waker, tx, move || {
                let result = ops::begin_operation().and_then(|_| {
                    if start {
                        ops::start_service(&settings)
                    } else {
                        ops::stop_service(&settings)
                    }
                });
                Msg::ServiceDone { start, result }
            });
        }
    }

    pub fn spawn_refresh(&mut self, fresh: bool) {
        if fresh {
            if self.refreshing {
                return;
            }
            self.refreshing = true;
        }
        let settings = self.settings.clone();
        self.spawn(move || {
            let result = ops::refresh_overview(&settings, fresh);
            if fresh {
                Msg::Refreshed(result)
            } else {
                match result {
                    Ok(overview) => Msg::Polled(overview),
                    Err(error) => Msg::Refreshed(Err(error)),
                }
            }
        });
    }
}

fn show_main(app: &mut AppControl<'_>, settings: &Settings, token: Option<&str>) {
    if app.windows().contains(&Window::MAIN) {
        app.focus_window_with_token(Window::MAIN, token);
    } else {
        app.open_window(Window::MAIN, window_options(settings));
        if token.is_some() {
            app.focus_window_with_token(Window::MAIN, token);
        }
    }
}

impl TrayApp {
    /// Show/focus the main window and schedule the post-map full repaint needed
    /// on X11 after a hidden window is mapped again.
    fn reveal_main(&mut self, app: &mut AppControl<'_>, token: Option<&str>) {
        show_main(app, &self.settings, token);
        self.show_repaint = 3;
    }
}

pub fn appearance_from_setting(value: &str) -> Appearance {
    match value {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::System,
    }
}

fn page_background(theme: &Theme) -> Color {
    theme.background.mix(theme.muted, 0.6).mix(theme.accent, 0.025)
}

/// A theme identical to the visible one apart from the motion duration.
/// CPUI compares the full theme and repaints every pixel when it changes;
/// alternating between this and the real theme over two frames forces a full
/// repaint after the window was mapped again. A non-color field is used so
/// CPUI does not start its hundreds-of-milliseconds theme color fade.
fn repaint_nudge_theme(theme: Theme) -> Theme {
    Theme {
        motion: theme.motion + 0.001,
        ..theme
    }
}

fn window_themes() -> (Theme, Theme) {
    let light = Theme::light();
    let dark = Theme::dark();
    (
        Theme {
            background: page_background(&light),
            ..light
        },
        Theme {
            background: page_background(&dark),
            ..dark
        },
    )
}

pub fn window_options(settings: &Settings) -> Options {
    let (width, height, min_width, min_height) = initial_window_size();
    let locale = if settings.locale.eq_ignore_ascii_case("en") {
        Locale::en()
    } else {
        Locale::zh_cn()
    };
    let (light_theme, dark_theme) = window_themes();
    Options::new("SoftEther Tray")
        .size(width, height)
        .min_size(min_width, min_height)
        .centered()
        // Match soft-ether-tray.desktop so the compositor can associate the
        // window with the installed desktop icon instead of a generic app.
        .app_id("soft-ether-tray")
        .appearance(appearance_from_setting(&settings.appearance))
        .themes(light_theme, dark_theme)
        // Keep the X11 window opaque: a transparent (ARGB) window loses its
        // contents when hidden to the tray and mapped again, leaving the
        // re-opened window blank. The theme background above already matches
        // the page background, so the pre-frame surface does not flash white.
        .icon(theme::window_icon())
        .locale(locale)
}

fn initial_window_size() -> (f32, f32, f32, f32) {
    let (screen_width, screen_height) = screen_size_logical().unwrap_or((1280.0, 800.0));
    window_size_for_screen(screen_width, screen_height)
}

fn window_size_for_screen(screen_width: f32, screen_height: f32) -> (f32, f32, f32, f32) {
    let width = (screen_width * 0.624)
        .min(896.0)
        .min((screen_width - 48.0).max(480.0));
    let height = (screen_height * 0.656)
        .min(600.0)
        .min((screen_height - 96.0).max(400.0));
    let min_width = (width * 0.8).max(480.0).min(width);
    let min_height = (height * 0.8).max(400.0).min(height);
    (width, height, min_width, min_height)
}

fn screen_size_logical() -> Option<(f32, f32)> {
    if let Some((width, height)) = std::env::var("WAYLAND_DISPLAY")
        .ok()
        .and_then(|_| wayland_screen_size())
    {
        return Some((width, height));
    }
    let (width, height) = x11_screen_size()?;
    let scale = desktop_scale_factor();
    Some((width / scale, height / scale))
}

fn wayland_screen_size() -> Option<(f32, f32)> {
    if let Some(output) = command_output("wlr-randr", &[]) {
        if let Some(size) = parse_wlr_screen_size(&output) {
            return Some(size);
        }
    }
    if let Some(output) = command_output("kscreen-doctor", &["-o"]) {
        if let Some(size) = parse_kscreen_size(&output) {
            return Some(size);
        }
    }
    None
}

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_wlr_screen_size(text: &str) -> Option<(f32, f32)> {
    let mut scale = desktop_scale_factor();
    for line in text.lines() {
        if let Some(value) = line.trim().strip_prefix("Scale:") {
            if let Ok(output_scale) = value.trim().parse::<f32>() {
                if output_scale.is_finite() && output_scale > 0.0 {
                    scale = output_scale;
                }
            }
        }
        if line.contains("current") {
            if let Some((width, height)) = parse_resolution(line) {
                return Some((width / scale, height / scale));
            }
        }
    }
    None
}

fn parse_kscreen_size(text: &str) -> Option<(f32, f32)> {
    let scale = desktop_scale_factor();
    text.lines().find_map(|line| {
        if !line.contains(" connected") {
            return None;
        }
        parse_resolution(line).map(|(width, height)| (width / scale, height / scale))
    })
}

fn parse_resolution(text: &str) -> Option<(f32, f32)> {
    text.split(|c: char| !c.is_ascii_digit() && c != 'x')
        .find_map(|part| {
            let (width, height) = part.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
}

fn x11_screen_size() -> Option<(f32, f32)> {
    let output = std::process::Command::new("xrandr")
        .arg("--current")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().find_map(|line| {
        if !line.contains(" connected") {
            return None;
        }
        line.split_whitespace().find_map(|part| {
            let (width, remainder) = part.split_once('x')?;
            let height = remainder.split(['+', ' ']).next()?;
            Some((width.parse::<f32>().ok()?, height.parse::<f32>().ok()?))
        })
    })
}

fn desktop_scale_factor() -> f32 {
    for variable in ["GDK_SCALE", "QT_SCALE_FACTOR"] {
        if let Ok(value) = std::env::var(variable) {
            if let Ok(scale) = value.parse::<f32>() {
                if scale.is_finite() && scale > 0.0 {
                    return scale;
                }
            }
        }
    }

    if let Some(text) = command_output("xrdb", &["-query"]) {
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("Xft.dpi:") {
                if let Ok(dpi) = value.trim().parse::<f32>() {
                    if dpi.is_finite() && dpi > 0.0 {
                        return dpi / 96.0;
                    }
                }
            }
        }
    }

    1.0
}

#[cfg(test)]
mod window_size_tests {
    use super::{parse_resolution, parse_wlr_screen_size, window_size_for_screen};

    #[test]
    fn initial_window_scales_with_available_logical_screen_size() {
        let (wide_width, wide_height, _, _) = window_size_for_screen(1440.0, 960.0);
        let (small_width, small_height, _, _) = window_size_for_screen(960.0, 640.0);

        assert!(wide_width > small_width);
        assert!(wide_height > small_height);
        assert!(wide_width <= 896.0);
        assert!(wide_height <= 600.0);
    }

    #[test]
    fn initial_window_keeps_compact_default_height() {
        let (width, height, _, _) = window_size_for_screen(1440.0, 960.0);

        assert!((width - 896.0).abs() < 0.5);
        assert!((height - 600.0).abs() < 0.5);
    }

    #[test]
    fn initial_window_leaves_room_for_system_chrome() {
        let (width, height, min_width, min_height) = window_size_for_screen(800.0, 600.0);

        assert!(width <= 752.0);
        assert!(height <= 504.0);
        assert!(min_width <= width);
        assert!(min_height <= height);
    }

    #[test]
    fn parses_physical_resolution_from_display_output() {
        assert_eq!(
            parse_resolution("eDP-1 connected primary 2160x1440+0+0"),
            Some((2160.0, 1440.0))
        );
    }

    #[test]
    fn parses_wayland_output_scale() {
        let output = "eDP-1 (enabled)\n  Scale: 1.500000\n  2160x1440 px, 60.000000 Hz (current)";

        assert_eq!(parse_wlr_screen_size(output), Some((1440.0, 960.0)));
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::appearance_from_setting;
    use cpui::Appearance;

    #[test]
    fn maps_saved_appearance_and_falls_back_to_system() {
        assert_eq!(appearance_from_setting("system"), Appearance::System);
        assert_eq!(appearance_from_setting("light"), Appearance::Light);
        assert_eq!(appearance_from_setting("dark"), Appearance::Dark);
        assert_eq!(appearance_from_setting("unknown"), Appearance::System);
    }
}

impl TrayApp {
    fn start(&mut self, app: &mut AppControl<'_>) {
        if self.started {
            return;
        }
        self.started = true;
        let waker = app.waker();
        self.waker = Some(waker.clone());
        if let Some(instance) = &self.instance {
            instance.wake_with(waker.clone());
        }

        // Tray icon; if unavailable the window stays open as a fallback.
        self.tray_tried = true;
        match Tray::new("cn.softether.tray", &theme::icon_bitmap()) {
            Ok(tray) => {
                tray.wake_with(waker.clone());
                self.tray = Some(tray);
                self.tray_signature = None;
                self.sync_tray();
            }
            Err(error) => {
                eprintln!("softether-tray: no tray icon: {error}");
            }
        }

        self.notifications = Notifications::new("SoftEther Tray", waker.clone()).ok();

        // Status poller and termination signal watcher.
        let poll_waker = waker.clone();
        let _ = ops::spawn_poller(self.shared_settings.clone(), self.tx.clone(), move || {
            poll_waker.wake()
        });
        let signal_waker = waker.clone();
        ops::spawn_signal_watcher(&TERMINATION_REQUESTED, move || signal_waker.wake());

        // First-screen readings.
        let settings = self.settings.clone();
        let tx = self.tx.clone();
        ops::spawn_job(waker.clone(), tx, move || {
            Msg::Refreshed(ops::refresh_overview(&settings, true))
        });
        let tx = self.tx.clone();
        ops::spawn_job(waker.clone(), tx, || Msg::AutostartLoaded(ops::autostart_enabled()));

        // Startup behavior.
        if self.settings.start_client_on_launch {
            self.service_starting = true;
            let settings = self.settings.clone();
            let tx = self.tx.clone();
            ops::spawn_job(waker.clone(), tx, move || {
                let result = ops::begin_operation()
                    .and_then(|_| ops::start_service(&settings));
                Msg::AutoStartServiceDone(result)
            });
        }
        if self.settings.routes.auto_connect {
            if let Some(name) = self.settings.active_account.clone() {
                let settings = self.settings.clone();
                let tx = self.tx.clone();
                ops::spawn_job(waker, tx, move || {
                    std::thread::sleep(Duration::from_secs(5));
                    let result = ops::begin_operation()
                        .and_then(|_| ops::do_connect(&settings, &name));
                    Msg::ActionDone {
                        action: Action::Connect { name },
                        result,
                    }
                });
            }
        }
    }

    fn build_tray_menu(&self) -> TrayMenu {
        let english = self.is_en();
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let service_running = self.overview.as_ref().map(|o| o.service_running).unwrap_or(false);
        let mut menu = TrayMenu::new().item(TrayItem::new(
            "open",
            tr("打开 SoftEther Tray", "Open SoftEther Tray"),
        ));
        menu = menu.separator();
        let mut seen = HashSet::new();
        let accounts: Vec<(String, bool)> = self
            .overview
            .as_ref()
            .map(|o| {
                o.accounts
                    .iter()
                    .filter(|a| seen.insert(a.name.clone()))
                    .map(|a| {
                        (
                            a.name.clone(),
                            softether_tray_lib::softether::status_is_connected(&a.status),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        if accounts.is_empty() {
            if service_running {
                menu = menu.item(TrayItem::new(
                    "no-account",
                    tr("（还没有连接配置）", "(No connection profiles)"),
                ));
            } else if self.is_service_starting() {
                menu = menu.item(TrayItem::new(
                    "starting-service",
                    tr("（正在启动服务…）", "(Starting service…)"),
                ));
            } else {
                menu = menu.item(TrayItem::new(
                    "start-service",
                    tr("（服务未启动）点击启动服务", "(Service stopped) Click to start"),
                ));
            }
        }
        for (name, up) in accounts {
            let (action, label) = if up {
                ("disconnect", tr("断开", "Disconnect"))
            } else {
                ("connect", tr("连接", "Connect"))
            };
            menu = menu.item(TrayItem::new(
                format!("{action}:{name}"),
                format!("{label} {name}"),
            ));
        }
        menu = menu.separator();
        menu = menu.item(TrayItem::new(
            "diag",
            tr("网络诊断…", "Network diagnostics…"),
        ));
        menu = menu.item(TrayItem::new(
            "quit",
            tr("退出 SoftEther Tray", "Quit SoftEther Tray"),
        ));
        menu
    }

    fn tray_tooltip(&self) -> String {
        let english = self.is_en();
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let connected_name = self
            .overview
            .as_ref()
            .and_then(|o| o.snapshot.as_ref())
            .filter(|s| s.connected)
            .map(|s| s.name.as_str());
        let service_running = self.overview.as_ref().map(|o| o.service_running).unwrap_or(false);
        match connected_name {
            Some(name) => format!("SoftEther VPN · {name} {}", tr("已连接", "connected")),
            None if service_running => tr("SoftEther VPN · 未连接", "SoftEther VPN · Disconnected").to_owned(),
            None if self.is_service_starting() => {
                tr("SoftEther VPN · 正在启动服务", "SoftEther VPN · Starting service").to_owned()
            }
            None => tr("SoftEther VPN · 服务未启动", "SoftEther VPN · Service stopped").to_owned(),
        }
    }

    pub fn sync_tray(&mut self) {
        let Some(tray) = &self.tray else { return };
        let english = self.is_en();
        let service_running = self.overview.as_ref().map(|o| o.service_running).unwrap_or(false);
        let connected_name = self
            .overview
            .as_ref()
            .and_then(|o| o.snapshot.as_ref())
            .filter(|s| s.connected)
            .map(|s| s.name.clone());
        let mut seen = HashSet::new();
        let items: Vec<(String, bool)> = self
            .overview
            .as_ref()
            .map(|o| {
                o.accounts
                    .iter()
                    .filter(|a| seen.insert(a.name.clone()))
                    .map(|a| {
                        (
                            a.name.clone(),
                            softether_tray_lib::softether::status_is_connected(&a.status),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let signature = TraySignature {
            english,
            service_running,
            connected_name,
            items,
        };
        if self.tray_signature.as_ref() == Some(&signature) {
            return;
        }
        let menu = self.build_tray_menu();
        tray.set_menu(&menu);
        tray.set_tooltip(&self.tray_tooltip());
        self.tray_signature = Some(signature);
    }

    fn notify(&mut self, title: &str, body: &str) {
        if !self.settings.notifications {
            return;
        }
        if let Some(notifications) = &self.notifications {
            let notification = Notification::new(title).body(body);
            if let Err(error) = notifications.send("softether-tray", notification) {
                if softether_tray_lib::i18n::is_en() {
                    self.toast_error(format!(
                        "Failed to show the desktop notification (the connection itself completed): {error}"
                    ));
                } else {
                    self.toast_error(format!(
                        "桌面通知发送失败（连接本身已完成）: {error}"
                    ));
                }
            }
        }
    }

    fn report_error(&mut self, title: &str, error: &str) {
        self.toast_error(error.to_owned());
        self.notify(title, error);
    }

    pub fn on_page_enter(&mut self, page: Page) {
        match page {
            Page::Diag => {
                if !self.diag_target_initialized {
                    self.diag_target = self.settings.diag_target.clone();
                    self.diag_target_initialized = true;
                }
                let settings = self.settings.clone();
                self.spawn(move || Msg::AutoTarget(ops::diag_default_target(&settings)));
            }
            Page::Profiles => {
                self.load_groups();
            }
            Page::Client => {
                if self.candidates.is_empty() && !self.scanning {
                    self.load_candidates(false);
                }
                self.client_dir_input = self.settings.vpn_dir.clone().unwrap_or_default();
            }
            Page::Nic => {
                self.spawn_refresh(false);
            }
            _ => {}
        }
    }

    pub fn load_groups(&mut self) {
        if self.groups_loading {
            return;
        }
        self.groups_loading = true;
        let settings = self.settings.clone();
        self.spawn(move || Msg::Groups(Ok(ops::client_account_groups(&settings))));
    }

    pub fn load_candidates(&mut self, announce: bool) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.scan_error = None;
        self.scan_announce = announce;
        let settings = self.settings.clone();
        self.spawn(move || Msg::Candidates(ops::list_client_candidates(&settings)));
    }

    fn handle_msg(&mut self, msg: Msg, app: &mut AppControl<'_>) {
        match msg {
            Msg::Polled(overview) => {
                self.set_overview(overview);
            }
            Msg::Refreshed(Ok(overview)) => {
                self.set_overview(overview);
                self.refreshing = false;
                self.overview_error = None;
                if self.manual_refresh_announce {
                    self.manual_refresh_announce = false;
                    self.toast_ok(t("overview.refreshed"));
                    if self.page == Page::Profiles {
                        self.load_groups();
                    }
                }
            }
            Msg::Refreshed(Err(error)) => {
                self.refreshing = false;
                self.manual_refresh_announce = false;
                self.overview_error = Some(error);
            }
            Msg::ActionDone { action, result } => {
                let key = match &action {
                    Action::Connect { name } => format!("connect:{name}"),
                    Action::Disconnect { name } => format!("disconnect:{name}"),
                };
                if self.busy.as_deref() == Some(key.as_str()) {
                    self.busy = None;
                    self.busy_text = None;
                }
                match result {
                    Ok(overview) => {
                        self.set_overview(overview);
                        match action {
                            Action::Connect { name } => {
                                let ip = self
                                    .overview
                                    .as_ref()
                                    .and_then(|o| o.iface_ipv4.clone())
                                    .unwrap_or_else(|| {
                                        softether_tray_lib::i18n::tr(
                                            "已建立隧道",
                                            "Tunnel established",
                                        )
                                        .to_owned()
                                    });
                                self.toast_ok(fmt("app.toastConnected", &[("name", &name)]));
                                self.notify(
                                    softether_tray_lib::i18n::tr("VPN 已连接", "VPN connected"),
                                    &format!("{name} · {ip}"),
                                );
                            }
                            Action::Disconnect { name } => {
                                self.toast_ok(fmt("app.toastDisconnected", &[("name", &name)]));
                                self.notify(
                                    softether_tray_lib::i18n::tr("VPN 已断开", "VPN disconnected"),
                                    &format!(
                                        "{name} · {}",
                                        softether_tray_lib::i18n::tr(
                                            "已清理网段路由",
                                            "Subnet routes cleaned up"
                                        )
                                    ),
                                );
                            }
                        }
                    }
                    Err(error) => {
                        let title = match action {
                            Action::Connect { .. } => {
                                softether_tray_lib::i18n::tr("连接失败", "Connection failed")
                            }
                            Action::Disconnect { .. } => {
                                softether_tray_lib::i18n::tr("断开失败", "Disconnection failed")
                            }
                        };
                        self.report_error(title, &error);
                        self.spawn_refresh(false);
                    }
                }
            }
            Msg::ServiceDone { start, result } => {
                if self.busy.as_deref() == Some("service") {
                    self.busy = None;
                    self.busy_text = None;
                }
                match result {
                    Ok(overview) => {
                        self.set_overview(overview);
                        if start {
                            self.toast_ok(t("app.toastServiceStarted"));
                        } else {
                            self.toast_ok(t("app.toastServiceStopped"));
                        }
                    }
                    Err(error) => {
                        let title = if start {
                            softether_tray_lib::i18n::tr("客户端未启动", "Service did not start")
                        } else {
                            softether_tray_lib::i18n::tr("操作未执行", "Action skipped")
                        };
                        self.report_error(title, &error);
                        self.spawn_refresh(false);
                    }
                }
            }
            Msg::SettingsSaved { generation, result } => {
                self.settings_saving = false;
                match result {
                    Ok(saved) => {
                        self.saved_generation = generation;
                        self.auto_state = AutoState::Saved;
                        self.auto_saved_at = Some(Instant::now());
                        self.auto_error = None;
                        self.auto_block_reason = None;
                        if generation == self.settings_generation {
                            self.settings = saved;
                            self.write_shared_settings();
                            self.settings_dirty = false;
                            self.settings_dirty_at = None;
                        } else if self.settings_dirty_at.is_none() {
                            self.settings_dirty_at = Some(Instant::now());
                        }
                    }
                    Err(error) => {
                        self.auto_state = AutoState::Error;
                        self.auto_error = Some(error);
                        self.settings_dirty_at = None;
                    }
                }
            }
            Msg::AccountDetail { name, result } => {
                let matches_request = matches!(self.modal, Some(Modal::AccountEdit))
                    && self.account.editing.as_deref() == Some(name.as_str());
                if !matches_request {
                    return;
                }
                self.account_loading = false;
                match result {
                    Ok(detail) => {
                        if matches!(self.modal, Some(Modal::AccountEdit)) {
                            self.account.editing = Some(detail.name.clone());
                            self.account.name = detail.name;
                            self.account.host = detail.host;
                            self.account.port = if detail.port == 0 { 443 } else { detail.port };
                            self.account.hub = detail.hub;
                            self.account.user = detail.user;
                            if self.account.nic.is_empty() {
                                self.account.nic = self
                                    .overview
                                    .as_ref()
                                    .and_then(|o| o.nics.first().map(|n| n.name.clone()))
                                    .unwrap_or_default();
                            }
                            self.account.encrypted = detail.encrypted;
                            self.account.no_udp_accel = detail.no_udp_accel;
                            self.account.initial_no_udp = detail.no_udp_accel;
                            self.account.compress = detail.compress;
                            self.account.max_tcp = if detail.max_tcp == 0 { 1 } else { detail.max_tcp };
                        }
                    }
                    Err(error) => self.toast_error(error),
                }
            }
            Msg::AccountSaved { original, result } => {
                self.account_saving = false;
                match result {
                    Ok(overview) => {
                        self.set_overview(overview);
                        self.modal = None;
                        let is_edit = original.is_some();
                        self.toast_ok(if is_edit {
                            t("account.saved")
                        } else {
                            t("account.created")
                        });
                        if self.account.no_udp_accel != self.account.initial_no_udp {
                            self.toast_ok(t("account.udpApplied"));
                        }
                        if self.page == Page::Profiles {
                            self.load_groups();
                        }
                    }
                    Err(error) => self.toast_error(error),
                }
            }
            Msg::AccountDeleted { name, result } => {
                if self
                    .busy
                    .as_deref()
                    .is_some_and(|key| key.starts_with("delete:"))
                {
                    self.busy = None;
                    self.busy_text = None;
                }
                match result {
                    Ok(overview) => {
                        if self.settings.active_account.as_deref() == Some(name.as_str()) {
                            self.settings.active_account = None;
                            self.write_shared_settings();
                        }
                        self.set_overview(overview);
                        self.toast_ok(fmt("profiles.deleted", &[("name", &name)]));
                        if self.page == Page::Profiles {
                            self.load_groups();
                        }
                    }
                    Err(error) => {
                        self.toast_error(error);
                        self.spawn_refresh(false);
                    }
                }
            }
            Msg::NicDone { action, result } => match action {
                NicAction::Create {
                    name,
                    return_to_account,
                } => {
                    self.nic_pending = None;
                    match result {
                        Ok(nics) => {
                            self.apply_nics(nics);
                            self.toast_ok(fmt("nic.created", &[("name", &name)]));
                            if return_to_account {
                                self.account.nic = name;
                                self.modal = Some(Modal::AccountEdit);
                            } else if matches!(self.modal, Some(Modal::NicName { .. })) {
                                self.modal = None;
                            }
                        }
                        Err(error) => self.toast_error(error),
                    }
                }
                NicAction::Delete { name } => {
                    self.nic_pending = None;
                    match result {
                        Ok(nics) => {
                            self.apply_nics(nics);
                            self.toast_ok(fmt("nic.deleted", &[("name", &name)]));
                        }
                        Err(error) => self.toast_error(error),
                    }
                }
                NicAction::Toggle { name, enabled } => {
                    self.nic_pending = None;
                    match result {
                        Ok(nics) => {
                            self.apply_nics(nics);
                            let key = if enabled {
                                "nic.disabled"
                            } else {
                                "nic.enabled"
                            };
                            self.toast_ok(fmt(key, &[("name", &name)]));
                        }
                        Err(error) => self.toast_error(error),
                    }
                }
            },
            Msg::DiagDone(result) => {
                self.diag_running = false;
                match result {
                    Ok(result) => {
                        let loss = format!("{:.0}", result.loss_percent);
                        self.toast_ok(fmt(
                            "diag.done",
                            &[("target", &result.target), ("loss", &loss)],
                        ));
                        self.diag_results.insert(0, result);
                        self.diag_results.truncate(8);
                        self.diag_error = None;
                    }
                    Err(error) => self.diag_error = Some(error),
                }
            }
            Msg::AutoTarget(target) => {
                self.diag_auto_target = target.unwrap_or_default();
            }
            Msg::Candidates(result) => {
                self.scanning = false;
                match result {
                    Ok(candidates) => {
                        self.candidates = candidates;
                        if self.scan_announce {
                            let usable = self.candidates.iter().filter(|c| c.usable).count();
                            if usable > 1 {
                                self.toast_ok(fmt(
                                    "client.scanFound",
                                    &[("n", &usable.to_string())],
                                ));
                            } else {
                                self.toast_ok(t("client.scanDone"));
                            }
                        }
                        self.scan_announce = false;
                        self.verify_custom_if_needed();
                    }
                    Err(error) => {
                        self.scan_error = Some(error);
                        self.scan_announce = false;
                    }
                }
            }
            Msg::Validated { dir, result } => {
                self.custom_checking = false;
                match result {
                    Ok(candidate) => {
                        let usable = candidate.usable;
                        let writable = candidate.writable;
                        self.custom_check = Some(candidate);
                        if usable && writable {
                            let running = self
                                .overview
                                .as_ref()
                                .map(|o| o.service_running)
                                .unwrap_or(false);
                            let running_dir = self
                                .overview
                                .as_ref()
                                .and_then(|o| o.running_dir.clone());
                            if running && running_dir.as_deref() != Some(dir.as_str()) {
                                self.open_modal(Modal::SwitchClient {
                                    dir,
                                    source: "custom".into(),
                                    connect_name: None,
                                });
                            }
                        }
                    }
                    Err(error) => {
                        self.scan_error = Some(error);
                        self.custom_check = None;
                    }
                }
            }
            Msg::Groups(result) => {
                self.groups_loading = false;
                self.groups_loaded = true;
                match result {
                    Ok(groups) => self.groups = groups,
                    Err(_) => self.groups = Vec::new(),
                }
            }
            Msg::Sources(result) => {
                if let Ok(sources) = result {
                    // Only advertise another client when the current client's
                    // config really has no profiles. While the service is down
                    // the live account list is empty even if profiles exist on
                    // disk, so checking only that list produced a false
                    // "switch to this client" prompt on startup.
                    let current_has_accounts = sources
                        .iter()
                        .any(|item| item.current && item.accounts > 0);
                    let accounts_loaded = self
                        .overview
                        .as_ref()
                        .is_some_and(|overview| !overview.accounts.is_empty());
                    self.other_source = if current_has_accounts || accounts_loaded {
                        None
                    } else {
                        sources
                            .into_iter()
                            .find(|item| !item.current && item.accounts > 0)
                    };
                }
            }
            Msg::RoutesDone(result) => {
                self.routes_running = false;
                match result {
                    Ok(report) => {
                        self.route_report = Some(report);
                        self.route_error = None;
                    }
                    Err(error) => {
                        self.route_error = Some(error);
                        self.route_report = None;
                    }
                }
            }
            Msg::AutostartLoaded(enabled) => {
                self.autostart = enabled;
                self.autostart_loaded = true;
            }
            Msg::AutostartSet { enabled, result } => {
                self.autostart_loaded = true;
                match result {
                    Ok(on) => {
                        self.autostart = on;
                        self.autostart_error = None;
                        self.toast_ok(if on {
                            t("settings.autostartOn")
                        } else {
                            t("settings.autostartOff")
                        });
                    }
                    Err(error) => {
                        self.autostart_error = Some(error.clone());
                        self.autostart = ops::autostart_enabled();
                        self.toast_error(error);
                    }
                }
                let _ = enabled;
            }
            Msg::ClientSwitched {
                dir,
                source,
                connect_name,
                result,
            } => {
                let key = match &connect_name {
                    Some(name) => format!("connect:{name}"),
                    None => "service".to_owned(),
                };
                if self.busy.as_deref() == Some(key.as_str()) {
                    self.busy = None;
                    self.busy_text = None;
                }
                match result {
                    Ok((overview, next_settings)) => {
                        self.settings = next_settings;
                        self.write_shared_settings();
                        self.settings_generation += 1;
                        self.saved_generation = self.settings_generation;
                        self.settings_dirty = false;
                        self.settings_dirty_at = None;
                        self.auto_state = AutoState::Idle;
                        self.auto_error = None;
                        self.auto_block_reason = None;
                        self.client_dir_input = self.settings.vpn_dir.clone().unwrap_or_default();
                        self.set_overview(overview);
                        if let Some(name) = connect_name {
                            let ip = self
                                .overview
                                .as_ref()
                                .and_then(|o| o.iface_ipv4.clone())
                                .unwrap_or_else(|| {
                                    softether_tray_lib::i18n::tr(
                                        "已建立隧道",
                                        "Tunnel established",
                                    )
                                    .to_owned()
                                });
                            self.toast_ok(fmt("app.toastConnected", &[("name", &name)]));
                            self.notify(
                                softether_tray_lib::i18n::tr("VPN 已连接", "VPN connected"),
                                &format!("{name} · {ip}"),
                            );
                        } else {
                            self.toast_ok(t("overview.switchedClient"));
                        }
                        let _ = (dir, source);
                        if self.page == Page::Profiles {
                            self.load_groups();
                        }
                    }
                    Err(error) => {
                        let title = if connect_name.is_some() {
                            softether_tray_lib::i18n::tr("连接失败", "Connection failed")
                        } else {
                            softether_tray_lib::i18n::tr("操作未执行", "Action skipped")
                        };
                        self.report_error(title, &error);
                        self.custom_check = None;
                        // A failed switch may have stopped the old client and written
                        // the new choice to disk before the new one failed to start.
                        let reloaded = Settings::load().normalized();
                        self.settings = reloaded;
                        self.write_shared_settings();
                        self.client_dir_input = self.settings.vpn_dir.clone().unwrap_or_default();
                        self.spawn_refresh(false);
                    }
                }
            }
            Msg::ShutdownDone => {
                app.quit();
            }
            Msg::AutoStartServiceDone(result) => {
                self.service_starting = false;
                match result {
                    Ok(overview) => {
                        // The service is up now: apply the fresh snapshot right
                        // away instead of waiting for the 2-second poller.
                        self.set_overview(overview);
                    }
                    Err(error) => {
                        self.notify(
                            softether_tray_lib::i18n::tr("客户端未启动", "Client did not start"),
                            &error,
                        );
                        if !self.startup_error_silent() {
                            self.toast_error(error);
                        }
                        self.spawn_refresh(true);
                    }
                }
            }
        }
        self.after_state_change();
    }

    fn startup_error_silent(&self) -> bool {
        false
    }

    pub fn set_overview(&mut self, overview: Overview) {
        let session = overview.snapshot.as_ref().map(|s| s.name.clone());
        if session != self.rate_session {
            self.rate_session = session;
            self.rates.clear();
            self.rate_prev = None;
        }
        self.record_rate(&overview);
        if let Some(snapshot) = &overview.snapshot {
            if self.selected_account != snapshot.name {
                self.selected_account = snapshot.name.clone();
            }
        } else if self.selected_account.is_empty() || !overview.accounts.iter().any(|a| a.name == self.selected_account) {
            let preferred = self.settings.active_account.clone();
            self.selected_account = preferred
                .filter(|name| overview.accounts.iter().any(|a| &a.name == name))
                .or_else(|| overview.accounts.first().map(|a| a.name.clone()))
                .unwrap_or_default();
        }
        self.overview = Some(overview);
        self.overview_error = None;
        self.after_state_change();
    }

    pub fn apply_nics(&mut self, nics: Arc<Vec<softether_tray_lib::softether::NicInfo>>) {
        if let Some(overview) = &mut self.overview {
            overview.nics = nics;
        }
    }

    fn record_rate(&mut self, overview: &Overview) {
        if overview.snapshot.is_none() {
            self.rates.clear();
            self.rate_prev = None;
            return;
        }
        let now = Instant::now();
        if let Some((at, rx, tx)) = self.rate_prev {
            let seconds = now.duration_since(at).as_secs_f64();
            if seconds > 0.2 {
                let rx_rate = (overview.link_rx_bytes.saturating_sub(rx) as f64 / seconds) as f32;
                let tx_rate = (overview.link_tx_bytes.saturating_sub(tx) as f64 / seconds) as f32;
                if self.rates.len() >= 40 {
                    self.rates.remove(0);
                }
                self.rates.push((rx_rate, tx_rate));
            }
        }
        self.rate_prev = Some((now, overview.link_rx_bytes, overview.link_tx_bytes));
    }

    fn after_state_change(&mut self) {
        self.update_other_source();
        if !self.settings_saving && self.settings_dirty_at.is_some() {
            // Autosave is attempted in update(); this call only keeps the query fresh.
        }
    }

    fn update_other_source(&mut self) {
        let accounts = self
            .overview
            .as_ref()
            .map(|o| o.accounts.len())
            .unwrap_or(0);
        if accounts > 0 {
            self.other_source = None;
            self.source_query_key = None;
            return;
        }
        let service_running = self
            .overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let vpn_dir = self.overview.as_ref().and_then(|o| o.vpn_dir.clone());
        let key = (
            service_running,
            vpn_dir,
            self.settings.vpn_dir.clone(),
            self.settings.client_source.as_deref().map(str::len).unwrap_or(0),
        );
        if self.source_query_key.as_ref() == Some(&key) {
            return;
        }
        self.source_query_key = Some(key);
        let settings = self.settings.clone();
        self.spawn(move || Msg::Sources(Ok(ops::account_sources(&settings))));
    }

    pub fn open_modal(&mut self, modal: Modal) {
        let was_open = self.modal.is_some();
        self.modal = Some(modal);
        if !was_open {
            self.modal_just_opened = true;
        }
    }

    pub fn attempt_autosave(&mut self, force: bool) {
        if self.settings_saving {
            return;
        }
        if !self.settings_dirty {
            if force {
                // no changes
            }
            return;
        }
        if let Some(at) = self.settings_dirty_at {
            if !force && at.elapsed() < Duration::from_millis(500) {
                return;
            }
        } else if !force {
            return;
        }
        let source = self
            .settings
            .client_source
            .as_deref()
            .unwrap_or("bundled");
        let dir_empty = self
            .settings
            .vpn_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none();
        if source != "bundled" && dir_empty {
            self.auto_state = AutoState::Blocked;
            self.auto_block_reason = Some(if source == "custom" {
                t("client.fillPath").to_owned()
            } else {
                t("client.chooseDir").to_owned()
            });
            self.settings_dirty_at = None;
            return;
        }
        if !(576..=1500).contains(&self.settings.routes.mtu) {
            self.auto_state = AutoState::Blocked;
            self.auto_block_reason = Some(t("settings.mtuRange").to_owned());
            self.settings_dirty_at = None;
            return;
        }
        let generation = self.settings_generation;
        let payload = self.settings.clone();
        self.settings_saving = true;
        self.auto_state = AutoState::Saving;
        self.auto_block_reason = None;
        self.auto_error = None;
        self.settings_dirty_at = None;
        self.spawn(move || Msg::SettingsSaved {
            generation,
            result: ops::prepare_settings(payload),
        });
    }

    pub fn verify_custom_if_needed(&mut self) {
        let source = self
            .settings
            .client_source
            .as_deref()
            .unwrap_or("bundled");
        if source != "custom" {
            return;
        }
        let dir = self.settings.vpn_dir.as_deref().unwrap_or("").trim().to_string();
        if dir.is_empty() || self.custom_check.is_some() || self.custom_checking {
            return;
        }
        if self.candidates.iter().any(|c| c.dir == dir) {
            return;
        }
        self.check_custom_dir();
    }

    pub fn check_custom_dir(&mut self) {
        let dir = self
            .settings
            .vpn_dir
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        if dir.is_empty() || self.custom_checking {
            return;
        }
        self.custom_checking = true;
        self.spawn(move || {
            let result = ops::validate_client_dir(&dir);
            Msg::Validated { dir, result }
        });
    }

    pub fn spawn_validate_from_input(&mut self) {
        let dir = self.client_dir_input.trim().to_string();
        if dir.is_empty() {
            return;
        }
        self.custom_checking = true;
        self.spawn(move || {
            let result = ops::validate_client_dir(&dir);
            Msg::Validated { dir, result }
        });
    }

    pub fn spawn_switch_client(
        &mut self,
        dir: &str,
        source: &str,
        connect_name: Option<String>,
    ) {
        if self.busy.is_some() {
            self.report_error(
                softether_tray_lib::i18n::tr("操作未执行", "Action skipped"),
                t("common.busy"),
            );
            return;
        }
        let settings = self.settings.clone();
        let dir = dir.to_string();
        let source = source.to_string();
        let key = match &connect_name {
            Some(name) => format!("connect:{name}"),
            None => "service".to_owned(),
        };
        self.busy = Some(key);
        self.busy_text = Some(
            if connect_name.is_some() {
                t("common.connecting")
            } else {
                t("overview.switchingClient")
            }
            .to_owned(),
        );
        let source_for_job = source.clone();
        let dir_for_job = dir.clone();
        let connect_for_job = connect_name.clone();
        self.spawn(move || {
            let result = ops::begin_operation().and_then(|_| {
                let source_opt = Some(source_for_job.as_str());
                match &connect_for_job {
                    Some(name) => {
                        ops::connect_in_client(&settings, &dir_for_job, name, source_opt)
                    }
                    None => ops::switch_client_dir(&settings, &dir_for_job, source_opt),
                }
            });
            Msg::ClientSwitched {
                dir,
                source,
                connect_name,
                result,
            }
        });
    }

    pub fn desired_nic_suggestion(&self) -> String {
        let names: Vec<String> = self
            .overview
            .as_ref()
            .map(|o| model::nic_names(&o.nics))
            .unwrap_or_default();
        model::next_nic_name(model::DEFAULT_NIC_NAME, &names)
    }

    pub fn request_create_nic(&mut self, name: &str, return_to_account: bool) {
        if self.nic_pending.is_some() {
            return;
        }
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let taken: Vec<String> = self
            .overview
            .as_ref()
            .map(|o| model::nic_names(&o.nics))
            .unwrap_or_default();
        let name = if taken.iter().any(|item| item.to_lowercase() == name.to_lowercase()) {
            model::next_nic_name(&name, &taken)
        } else {
            name
        };
        self.nic_pending = Some(name.clone());
        let settings = self.settings.clone();
        let job_name = name.clone();
        self.spawn(move || {
            let result = ops::begin_operation()
                .and_then(|_| ops::create_nic_flow(&settings, &job_name));
            Msg::NicDone {
                action: NicAction::Create {
                    name: name.clone(),
                    return_to_account,
                },
                result,
            }
        });
        let _ = name;
    }

    pub fn request_delete_nic(&mut self, name: &str) {
        if self.nic_pending.is_some() {
            return;
        }
        let name = name.to_string();
        self.nic_pending = Some(name.clone());
        let settings = self.settings.clone();
        let job_name = name.clone();
        self.spawn(move || {
            let result = ops::begin_operation()
                .and_then(|_| ops::delete_nic_flow(&settings, &job_name));
            Msg::NicDone {
                action: NicAction::Delete { name: name.clone() },
                result,
            }
        });
    }

    pub fn request_toggle_nic(&mut self, name: &str, enabled: bool) {
        if self.nic_pending.is_some() {
            return;
        }
        let name = name.to_string();
        self.nic_pending = Some(name.clone());
        let settings = self.settings.clone();
        let job_name = name.clone();
        self.spawn(move || {
            let result = ops::begin_operation()
                .and_then(|_| ops::set_nic_enabled_flow(&settings, &job_name, enabled));
            Msg::NicDone {
                action: NicAction::Toggle {
                    name: name.clone(),
                    enabled,
                },
                result,
            }
        });
    }

    pub fn request_save_account(&mut self) {
        if self.account_saving || !self.account.can_save() {
            return;
        }
        self.account_saving = true;
        let settings = self.settings.clone();
        let original = self.account.editing.clone();
        let input = self.account.input();
        let original_job = original.clone();
        self.spawn(move || {
            let result = ops::begin_operation().and_then(|_| {
                ops::save_account_flow(&settings, original_job.as_deref(), &input)
            });
            Msg::AccountSaved { original, result }
        });
    }

    pub fn request_delete_account(&mut self, name: &str) {
        if self.busy.is_some() {
            self.toast_error(t("common.busy"));
            return;
        }
        let name = name.to_string();
        self.busy = Some(format!("delete:{name}"));
        let mut settings = self.settings.clone();
        let job_name = name.clone();
        self.spawn(move || {
            let result = ops::begin_operation().and_then(|_| {
                ops::delete_account_flow(&mut settings, &job_name).map(|(overview, _)| overview)
            });
            Msg::AccountDeleted {
                name: name.clone(),
                result,
            }
        });
    }

    pub fn request_autostart(&mut self, enabled: bool) {
        self.autostart_error = None;
        let job_enabled = enabled;
        self.spawn(move || Msg::AutostartSet {
            enabled: job_enabled,
            result: ops::set_autostart(job_enabled),
        });
    }

    pub fn request_diag(&mut self) {
        if self.diag_running {
            return;
        }
        let target = if !self.diag_target.trim().is_empty() {
            self.diag_target.trim().to_string()
        } else {
            self.diag_auto_target.trim().to_string()
        };
        if target.is_empty() {
            return;
        }
        self.diag_running = true;
        self.diag_error = None;
        let count = self.diag_count.clamp(1, 100);
        self.spawn(move || Msg::DiagDone(softether_tray_lib::accounts::ping(&target, count)));
    }

    pub fn request_verify_routes(&mut self) {
        if self.routes_running {
            return;
        }
        self.routes_running = true;
        self.route_error = None;
        let settings = self.settings.clone();
        self.spawn(move || Msg::RoutesDone(ops::verify_routes(&settings)));
    }

    pub fn request_quit(&mut self) {
        self.quit_requested = true;
        // Remove the tray icon right away; waiting for the background client
        // shutdown makes the icon linger for seconds after the user quits.
        self.tray = None;
        self.tray_signature = None;
    }

    fn begin_shutdown(&mut self) {
        if self.shutdown_started {
            return;
        }
        self.shutdown_started = true;
        let settings = self.settings.clone();
        self.spawn(move || {
            let _guard = ops::lock_operation();
            ops::shutdown_client(&settings);
            Msg::ShutdownDone
        });
    }

    pub fn auto_text(&self) -> String {
        match self.auto_state {
            AutoState::Saving => t("common.saving").to_owned(),
            AutoState::Saved => t("settings.saved").to_owned(),
            AutoState::Blocked => fmt(
                "settings.pendingHint",
                &[(
                    "reason",
                    self.auto_block_reason.as_deref().unwrap_or(""),
                )],
            ),
            AutoState::Error => self.auto_error.clone().unwrap_or_default(),
            AutoState::Idle => String::new(),
        }
    }

    pub fn auto_text_for(&self, idle_key: Option<&'static str>) -> String {
        match self.auto_state {
            AutoState::Idle => idle_key.map(t).unwrap_or_default().to_owned(),
            _ => self.auto_text(),
        }
    }
}

impl App for TrayApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        softether_tray_lib::i18n::set_locale(&self.settings.locale);
        let locale = if self.is_en() {
            Locale::en()
        } else {
            Locale::zh_cn()
        };
        let frame_elapsed = ui.elapsed();
        if self.repaint_frame != Some(frame_elapsed) {
            self.repaint_frame = Some(frame_elapsed);
            // Frame after reveal: 3 -> 2 (paint nudged), next frame 2 -> 1
            // (restore and repaint whole), then back to idle.
            self.show_repaint = match self.show_repaint {
                3 => 2,
                2 => 1,
                1 => 0,
                other => other,
            };
        }
        ui.set_locale(locale);
        ui.set_appearance(appearance_from_setting(&self.settings.appearance));
        match self.show_repaint {
            2 => {
                let (light, dark) = window_themes();
                ui.set_themes(repaint_nudge_theme(light), repaint_nudge_theme(dark));
                ui.request_repaint();
            }
            1 => {
                let (light, dark) = window_themes();
                ui.set_themes(light, dark);
            }
            _ => {}
        }
        let theme = ui.theme();
        let background = theme.background;
        ui.container(Style::column().fill().bg(background))
            .children(|ui| {
                ui.row().w_fill().h_fill().children(|ui| {
                    self.render_sidebar(ui);
                    ui.container(
                        Style::column()
                            .w_fill()
                            .h_fill()
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.key(std::mem::discriminant(&self.page), |ui| self.render_page(ui));
                    });
                });
            });
        self.render_modal(ui);
        self.drain_toasts(ui);

        let mut delays: Vec<Duration> = Vec::new();
        if self.settings_dirty {
            if let Some(at) = self.settings_dirty_at {
                let elapsed = at.elapsed();
                if elapsed < Duration::from_millis(500) {
                    delays.push(Duration::from_millis(500) - elapsed);
                }
            }
        }
        if self.auto_state == AutoState::Saved {
            if let Some(at) = self.auto_saved_at {
                let elapsed = at.elapsed();
                if elapsed < Duration::from_millis(1800) {
                    delays.push(Duration::from_millis(1800) - elapsed);
                }
            }
        }
        if let Some(at) = self.pending_remove_at {
            let elapsed = at.elapsed();
            if elapsed >= Duration::from_millis(1600) {
                self.pending_remove_subnet = None;
                self.pending_remove_at = None;
            } else {
                delays.push(Duration::from_millis(1600) - elapsed);
            }
        }
        if self.auto_state == AutoState::Saved {
            if let Some(at) = self.auto_saved_at {
                if at.elapsed() >= Duration::from_millis(1800) {
                    self.auto_state = AutoState::Idle;
                    self.auto_saved_at = None;
                }
            }
        }
        if self.settings_dirty
            && !self.settings_saving
            && self
                .settings_dirty_at
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(500))
        {
            self.attempt_autosave(false);
            if self.settings_saving {
                ui.request_repaint();
            }
        }
        if self.diag_running {
            ui.request_repaint_after(Duration::from_millis(250));
        }
        if let Some(delay) = delays.into_iter().min() {
            ui.request_repaint_after(delay);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.started {
            self.start(app);
        }

        let mut activation: Option<Option<String>> = None;
        if let Some(instance) = &self.instance {
            for item in instance.activations() {
                if item.args().iter().any(|arg| arg == "--hidden") {
                    continue;
                }
                activation = Some(item.activation_token().map(str::to_owned));
            }
        }
        if let Some(token) = activation {
            if let Some(instance) = &self.instance {
                instance.wake_with(app.waker());
            }
            self.reveal_main(app, token.as_deref());
        }

        let tray_events: Vec<TrayEvent> = self
            .tray
            .as_ref()
            .map(|tray| tray.events().collect())
            .unwrap_or_default();
        for event in tray_events {
            match event {
                TrayEvent::Clicked => self.reveal_main(app, None),
                TrayEvent::Menu(id) => match id.as_str() {
                    "open" => self.reveal_main(app, None),
                    "quit" => self.request_quit(),
                    "diag" => {
                        if self.page != Page::Diag {
                            self.page = Page::Diag;
                            self.on_page_enter(Page::Diag);
                        }
                        self.reveal_main(app, None);
                    }
                    "start-service" => self.spawn_service(true),
                    other => {
                        if let Some(name) = other.strip_prefix("connect:") {
                            self.spawn_action(Action::Connect {
                                name: name.to_owned(),
                            });
                        } else if let Some(name) = other.strip_prefix("disconnect:") {
                            self.spawn_action(Action::Disconnect {
                                name: name.to_owned(),
                            });
                        }
                    }
                },
                _ => {}
            }
        }

        let messages: Vec<Msg> = self.rx.try_iter().collect();
        for message in messages {
            self.handle_msg(message, app);
        }

        if let Some(notifications) = &self.notifications {
            for _ in notifications.clicked() {
                self.reveal_main(app, None);
            }
        }

        if let Some(at) = self.pending_remove_at {
            if at.elapsed() >= Duration::from_millis(1600) {
                self.pending_remove_subnet = None;
                self.pending_remove_at = None;
            }
        }
        if self.auto_state == AutoState::Saved {
            if let Some(at) = self.auto_saved_at {
                if at.elapsed() >= Duration::from_millis(1800) {
                    self.auto_state = AutoState::Idle;
                    self.auto_saved_at = None;
                }
            }
        }
        if self.settings_dirty && self.settings_dirty_at.is_some() {
            self.attempt_autosave(false);
        }
        if TERMINATION_REQUESTED.swap(false, Ordering::SeqCst) {
            self.quit_requested = true;
        }
        if self.hide_requested {
            self.hide_requested = false;
            app.hide_window(Window::MAIN);
        }
        if self.quit_requested && !self.shutdown_started {
            self.begin_shutdown();
        }
        if self.tray_tried
            && self.tray.is_none()
            && app.windows().is_empty()
            && !self.quit_requested
            && !self.shutdown_started
        {
            app.open_window(Window::MAIN, window_options(&self.settings));
        }
        self.sync_tray();
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window != Window::MAIN {
            return true;
        }
        if self.tray.is_some() && self.settings.minimize_on_close {
            self.hide_requested = true;
        } else {
            self.quit_requested = true;
        }
        if let Some(waker) = &self.waker {
            waker.wake();
        }
        false
    }
}
