//! Native shell adapter. All callbacks execute on the single message-loop thread.
mod alerts_view;
mod ambient_view;
mod app_names;
mod click_through;
pub mod clipboard;
mod clipboard_view;
mod dark_menu;
mod launcher;
mod launcher_editor;
mod launcher_view;
mod live_view;
mod lock_cover;
pub mod media;
mod media_view;
mod navigation;
mod placement;
mod popover;
mod preferences;
mod privacy_view;
mod settings_view;
mod settings_window;
mod shelf_view;
#[cfg(test)]
mod site_images;
mod surface;
pub mod system_info;
mod system_view;
mod system_worker;
mod timer_view;
mod worker;

use island_core::{
    Transition, distance,
    placement::{Drag, Placement, fit},
    visibility::Visibility,
};
use island_ui::dimensions;
use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    ptr::null_mut,
    sync::atomic::{AtomicIsize, Ordering},
    time::Instant,
};
use surface::{Surface, Typography};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::*, RemoteDesktop::*, Threading::*},
        UI::{
            Accessibility::*, Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*,
            Shell::*, WindowsAndMessaging::*,
        },
    },
    w,
};

const CLASS: windows_sys::core::PCWSTR = w!("Galet.Native");
const TRAY: u32 = WM_APP + 1;
/// Posted by a second launch so that the running island shows itself.
const WAKE: u32 = WM_APP + 4;
const ENVIRONMENT: u32 = WM_APP + 2;
const OUTSIDE: u32 = WM_APP + 3;
const SAVE_FAILED: u32 = WM_APP + 5;
const MEDIA_CHANGED: u32 = WM_APP + 6;
const HOTKEY_ID: i32 = 1;
const FRAME: usize = 1;
const SHELL_RECOVERY: usize = 2;
fn diagnostic(message: &str) {
    use std::io::Write;
    if let Ok(path) = std::env::var("ISLAND_DIAGNOSTICS_PATH")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}
static WINDOW: AtomicIsize = AtomicIsize::new(0);
thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }
thread_local! { static ESCAPE_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static SHELL_MESSAGE: Cell<u32> = const { Cell::new(0) }; }
thread_local! { static SHELL_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static MEDIA_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static TIMER_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static LAUNCHER_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static SYSTEM_PENDING: Cell<bool> = const { Cell::new(false) }; }
// 0: none, 1: power status changed, 2: resumed from sleep (wins over a status change).
thread_local! { static POWER_PENDING: Cell<u8> = const { Cell::new(0) }; }
thread_local! { static CAPTURE_LOST: Cell<bool> = const { Cell::new(false) }; }
// Bit 1: the clipboard changed; bit 2: the worker has a capture.
thread_local! { static CLIPBOARD_PENDING: Cell<u8> = const { Cell::new(0) }; }
thread_local! { static SHELF_PENDING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static ADDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }
thread_local! { static PICKING: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static SETTINGS_PENDING: Cell<bool> = const { Cell::new(false) }; }
#[cfg(test)]
static NATIVE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Moving {
    gesture: Drag,
    original: preferences::Settings,
}

struct App {
    alerts: alerts_view::View,
    live: live_view::View,
    lock: lock_cover::View,
    ambient: ambient_view::View,
    clipboard: clipboard_view::View,
    shelf: shelf_view::View,
    privacy: privacy_view::View,
    launcher: launcher_view::View,
    system: system_view::View,
    timer: timer_view::View,
    navigation: island_ui::navigation::Feedback,
    wheel: navigation::Wheel,
    popover: Option<popover::Popup>,
    media_worker: Option<media::Worker>,
    media_view: media_view::View,
    hwnd: HWND,
    transition: Transition,
    epoch: Instant,
    surface: Option<Surface>,
    typography: Option<Typography>,
    scale: f64,
    bounds: RECT,
    radius: f64,
    hidden: bool,
    focused: bool,
    return_focus: HWND,
    mouse: HHOOK,
    events: Vec<HWINEVENTHOOK>,
    tray: NOTIFYICONDATAW,
    icon: HICON,
    settings: preferences::Settings,
    writer: Option<preferences::Writer>,
    visibility: Visibility,
    moving: Option<Moving>,
    move_armed: bool,
    suppress_release: bool,
    hotkey: bool,
    through: click_through::View,
    render_key: Option<(i32, i32, u64, u64, bool, u64)>,
    shell_retry_pending: bool,
    shell_attempts: u8,
    mode_error: Option<String>,
    error: Option<io::Error>,
}

impl App {
    fn for_window(hwnd: HWND) -> Self {
        Self {
            alerts: alerts_view::View::default(),
            live: live_view::View::default(),
            lock: lock_cover::View::default(),
            ambient: ambient_view::View::default(),
            clipboard: clipboard_view::View::default(),
            shelf: shelf_view::View::default(),
            privacy: privacy_view::View::default(),
            launcher: launcher_view::View::default(),
            system: system_view::View::default(),
            timer: timer_view::View::default(),
            navigation: island_ui::navigation::Feedback::default(),
            wheel: Default::default(),
            popover: None,
            media_worker: None,
            media_view: media_view::View::default(),
            hwnd,
            transition: Transition::default(),
            epoch: Instant::now(),
            surface: None,
            typography: None,
            scale: 1.0,
            bounds: RECT::default(),
            radius: 16.0,
            hidden: false,
            focused: false,
            return_focus: null_mut(),
            mouse: null_mut(),
            events: Vec::new(),
            tray: NOTIFYICONDATAW::default(),
            icon: null_mut(),
            settings: preferences::Settings::default(),
            writer: None,
            visibility: Visibility::default(),
            moving: None,
            move_armed: false,
            suppress_release: false,
            hotkey: false,
            through: Default::default(),
            render_key: None,
            shell_retry_pending: false,
            shell_attempts: 0,
            mode_error: None,
            error: None,
        }
    }

    fn new(hwnd: HWND) -> io::Result<Self> {
        let mut app = Self::for_window(hwnd);
        // SAFETY: all callbacks run out-of-context on this thread; HWND lives until run() cleanup.
        unsafe {
            app.icon = make_icon()?;
            app.tray.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            app.tray.hWnd = hwnd;
            app.tray.uID = 1;
            app.tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            app.tray.uCallbackMessage = TRAY;
            app.tray.hIcon = app.icon;
            let tip: Vec<u16> = "Galet — clic droit pour le menu".encode_utf16().collect();
            app.tray.szTip[..tip.len()].copy_from_slice(&tip);
            if Shell_NotifyIconW(NIM_ADD, &app.tray) == 0 {
                return Err(io::Error::other(
                    "Impossible de créer l'icône de notification",
                ));
            }
            let taskbar_message = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar_message == 0 {
                return Err(io::Error::last_os_error());
            }
            SHELL_MESSAGE.set(taskbar_message);
            for event in [
                EVENT_SYSTEM_FOREGROUND,
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_SYSTEM_MINIMIZEEND,
            ] {
                let hook = SetWinEventHook(
                    event,
                    event,
                    null_mut(),
                    Some(win_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_null() {
                    return Err(io::Error::last_os_error());
                }
                app.events.push(hook);
            }
        }
        let path = preferences::path()?;
        match preferences::load(&path) {
            Ok(settings) => app.settings = settings,
            Err(error) => {
                app.mode_error = Some(format!(
                    "Préférences illisibles : {error}. Position réinitialisée."
                ))
            }
        }
        app.writer = Some(preferences::Writer::new(path, hwnd as isize)?);
        app.timer
            .model
            .configure(app.settings.timer, app.settings.timer_mode);
        app.persist(); // Also creates a documented editable file on first launch.
        app.apply_appearance();
        if let Some((modifiers, key)) =
            preferences::hotkey(&app.settings.shortcut).map_err(io::Error::other)?
        {
            // SAFETY: registration belongs to this HWND/thread and is released on drop.
            app.hotkey = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, modifiers, key) } != 0;
            if !app.hotkey {
                app.mode_error = Some("Raccourci indisponible : choisissez une autre combinaison dans settings.ini. L'icône système reste utilisable.".into());
            }
        }
        if std::env::args().any(|a| a == "--integrated") {
            diagnostic("--integrated retired; floating only, no reservation");
        }
        // SAFETY: session messages for our window until it is destroyed. Without them
        // only the unlock animation is missing.
        if unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } == 0 {
            diagnostic("session notifications unavailable");
        }
        app.shelf_apply();
        app.clipboard_apply(); // only with the consent saved earlier
        app.alerts_power()?; // reference reading, so the next event is a transition
        if let Err(error) = app.lock_recover() {
            diagnostic(&format!("lock screen not restored: {error}"));
        }
        app.frame()?;
        app.environment();
        if app.settings.modules.media_enabled {
            app.media_worker = Some(media::Worker::new(hwnd as isize)?);
        }
        if app.settings.modules.launcher_visible() {
            app.launcher_load()?;
        }
        Ok(app)
    }

    fn time(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    fn persist(&self) {
        if let Some(writer) = &self.writer {
            writer.submit(self.settings.clone());
        }
    }

    fn synchronize_visibility(&mut self) -> io::Result<()> {
        let hidden = self.visibility.hidden();
        if hidden == self.hidden {
            return Ok(());
        }
        self.hidden = hidden;
        if hidden {
            self.close_popover(false);
            self.finish_move(false)?;
            self.move_armed = false;
            self.set_expanded(false)?;
            self.release_keyboard_focus(false);
            // SAFETY: only our live window.
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        } else {
            self.frame()?;
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        Ok(())
    }

    fn show_compact(&mut self, reset: bool) -> io::Result<()> {
        self.finish_move(false)?;
        self.move_armed = false;
        if reset {
            self.settings.monitor.clear();
            self.settings.position = Placement::default();
            self.persist();
        }
        self.visibility.restore_normal();
        self.environment();
        self.synchronize_visibility()?;
        self.set_expanded(false)?;
        self.release_keyboard_focus(true);
        self.frame()
    }

    fn begin_move(&mut self, point: [i32; 2]) -> io::Result<()> {
        self.close_popover(false);
        if self.hidden {
            return Ok(());
        }
        self.focus_for_explicit_open();
        // A gesture must never capture other applications' input if activation was denied.
        if !self.focused {
            self.move_armed = false;
            self.suppress_release = true;
            return Ok(());
        }
        let monitor = placement::find(&self.settings.monitor)?;
        let size = [
            (172.0 * self.scale).round() as i32,
            (32.0 * self.scale).round() as i32,
        ];
        let anchor =
            self.settings
                .position
                .point(monitor.area, size, (8.0 * self.scale).round() as i32);
        self.moving = Some(Moving {
            gesture: Drag {
                start: point,
                anchor,
                moved: false,
            },
            original: self.settings.clone(),
        });
        self.move_armed = false;
        // SAFETY: explicit gesture, foreground HWND, capture released on every termination path.
        unsafe {
            SetCapture(self.hwnd);
        }
        if unsafe { GetCapture() } != self.hwnd {
            self.moving = None;
            self.suppress_release = true;
        }
        Ok(())
    }

    fn move_pointer(&mut self, point: [i32; 2]) -> io::Result<()> {
        let dpi = (self.scale * 96.0).round() as u32;
        // SAFETY: metric queries only, no settings mutation.
        let threshold = unsafe {
            [
                GetSystemMetricsForDpi(SM_CXDRAG, dpi).max(4),
                GetSystemMetricsForDpi(SM_CYDRAG, dpi).max(4),
            ]
        };
        if let Some(moving) = &mut self.moving
            && let Some(anchor) = moving.gesture.update(point, threshold)
        {
            let monitor = placement::at(point)?;
            self.settings.position = Placement::from_point(
                anchor,
                monitor.area,
                [
                    (172.0 * self.scale).round() as i32,
                    (32.0 * self.scale).round() as i32,
                ],
                (8.0 * self.scale).round() as i32,
            );
            self.settings.monitor = monitor.name;
            self.frame()?;
        }
        Ok(())
    }

    fn finish_move(&mut self, commit: bool) -> io::Result<()> {
        if let Some(moving) = self.moving.take() {
            self.suppress_release = true;
            if !commit {
                self.settings = moving.original;
            }
            // Clear state before ReleaseCapture's synchronous WM_CAPTURECHANGED.
            unsafe {
                if GetCapture() == self.hwnd {
                    ReleaseCapture();
                }
            }
            if commit && moving.gesture.moved {
                self.persist();
            }
            self.frame()?;
            if !self.transition.expanded {
                self.release_keyboard_focus(true);
            }
        }
        Ok(())
    }

    fn schedule_shell_recovery(&mut self) {
        if self.shell_retry_pending {
            return;
        }
        self.shell_retry_pending = true;
        self.shell_attempts = 0;
        // Coalesce repeated notifications for our sole HWND.
        // SAFETY: timer is bounded to at most three attempts, killed on all exit paths.
        if unsafe { SetTimer(self.hwnd, SHELL_RECOVERY, 250, None) } == 0 {
            self.shell_retry_pending = false;
            self.mode_error = Some("Restauration de l’icône impossible".into());
        }
    }

    fn restore_shell(&mut self) {
        if !self.shell_retry_pending {
            return;
        } // KillTimer does not discard already queued messages.
        unsafe {
            KillTimer(self.hwnd, SHELL_RECOVERY);
        }
        self.shell_attempts += 1;
        // SAFETY: our tray data and HWND stay valid, no Explorer manipulation.
        let tray_ok = unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.tray) != 0
                || Shell_NotifyIconW(NIM_MODIFY, &self.tray) != 0
        };
        if tray_ok {
            self.shell_retry_pending = false;
        } else if self.shell_attempts < 3
            && unsafe { SetTimer(self.hwnd, SHELL_RECOVERY, 1000, None) } != 0
        {
            return;
        } else {
            self.shell_retry_pending = false;
            self.mode_error = Some(if self.hotkey {
                "Restauration de l'icône système impossible. Le raccourci configuré reste disponible.".into()
            } else {
                "Restauration de l'icône système impossible. Aucun raccourci global n'est enregistré.".into()
            });
        }
        let result = self.frame();
        self.record(result);
        self.environment();
    }

    fn remember_foreground(&mut self) {
        // SAFETY: borrowed HWND identity only; never destroyed or dereferenced by this app.
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground != self.hwnd {
                self.return_focus = foreground;
            }
        }
    }

    fn focus_for_explicit_open(&mut self) {
        // SAFETY: HWND belongs to this UI thread. Called only for a click/menu/key action.
        // Activation sends synchronous messages: their default processing must still run
        // when APP is already borrowed. Never attach input queues or retry a denied request.
        unsafe {
            if self.hidden || IsWindowVisible(self.hwnd) == 0 {
                return;
            }
            self.remember_foreground();
            SetForegroundWindow(self.hwnd);
            if GetForegroundWindow() == self.hwnd {
                SetFocus(self.hwnd);
            }
            self.focused = GetForegroundWindow() == self.hwnd && GetFocus() == self.hwnd;
            if !self.focused {
                diagnostic("explicit keyboard focus request not granted");
            }
        }
    }

    fn release_keyboard_focus(&mut self, restore_previous: bool) {
        let previous = std::mem::replace(&mut self.return_focus, null_mut());
        // SAFETY: borrowed HWND is validated before use. Do not reactivate anything after
        // an outside click/Alt+Tab, or if another application is already in the foreground.
        unsafe {
            if restore_previous
                && GetForegroundWindow() == self.hwnd
                && !previous.is_null()
                && IsWindow(previous) != 0
                && IsWindowVisible(previous) != 0
                && IsIconic(previous) == 0
                && SetForegroundWindow(previous) == 0
            {
                diagnostic("previous foreground restoration not granted");
            }
            self.focused = GetForegroundWindow() == self.hwnd && GetFocus() == self.hwnd;
        }
    }

    fn toggle_explicit(&mut self) -> io::Result<()> {
        let expanded = !self.transition.expanded;
        if expanded {
            self.focus_for_explicit_open();
        } else {
            self.release_keyboard_focus(true);
        }
        self.set_expanded(expanded)
    }

    fn set_expanded(&mut self, expanded: bool) -> io::Result<()> {
        // Never carry a previously focused activation toggle across panel sessions.
        self.navigation = island_ui::navigation::Feedback::default();
        if !expanded {
            self.close_popover(false);
            self.media_view.focus = None;
            self.media_view.hover = None;
            self.media_view.pressed = None;
            self.hover_collapsed();
        }
        // SAFETY: reads a system preference; bool buffer is a Win32 BOOL.
        unsafe {
            let mut animations: i32 = 1;
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animations as *mut i32).cast(),
                0,
            );
            self.transition.set(
                expanded,
                self.time(),
                animations != 0
                    && self.settings.appearance.motion != island_core::appearance::Motion::Off
                    && !self.hidden,
            );
            if expanded && self.mouse.is_null() {
                self.mouse = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_hook),
                    GetModuleHandleW(null_mut()),
                    0,
                );
                if self.mouse.is_null() {
                    return Err(io::Error::last_os_error());
                }
            } else if !expanded && !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
                self.mouse = null_mut();
            }
            self.frame()?;
            if self.transition.active() && SetTimer(self.hwnd, FRAME, 15, None) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn frame(&mut self) -> io::Result<()> {
        self.reconcile_timer();
        // SAFETY: live HWND and initialized monitor info, no retained pointers to stack data.
        unsafe {
            let monitor = placement::find(&self.settings.monitor)?;
            if self.settings.monitor != monitor.name {
                if !self.settings.monitor.is_empty() {
                    self.settings.position = Placement::default();
                }
                self.settings.monitor = monitor.name.clone();
            }
            self.scale = GetDpiForWindow(self.hwnd).max(96) as f64 / 96.0
                * f64::from(self.settings.appearance.zoom)
                / 100.0;
            let progress = self.transition.sample(self.time());
            // Before rendering: a page that just settled must not show previous values.
            self.system_sync();
            self.shelf_sync();
            self.alerts_sync();
            self.live_sync();
            let banner = self.alerts.banner.sample(self.time());
            let banner_shown = progress <= 0.0 && banner > 0.0;
            let (width, height, radius) = if banner_shown {
                let (w, h, r) = dimensions(0.0, self.scale);
                let wide = (alerts_view::BANNER_WIDTH * self.scale).round();
                (w + ((wide - f64::from(w)) * banner).round() as i32, h, r)
            } else {
                dimensions(progress, self.scale)
            };
            let anchor = self.settings.position.point(
                monitor.area,
                [
                    (172.0 * self.scale).round() as i32,
                    (32.0 * self.scale).round() as i32,
                ],
                (island_ui::TOP_MARGIN * self.scale).round() as i32,
            );
            let [x, y] = fit(anchor, [width, height], monitor.area);
            let old_bounds = self.bounds;
            self.bounds = RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            };
            self.radius = radius;
            self.click_through_sync()?;
            if self.hidden {
                self.timer_schedule()?;
                self.stop_media_timer();
                self.render_key = None;
                KillTimer(self.hwnd, FRAME);
                return Ok(());
            }
            if self
                .typography
                .as_ref()
                .is_none_or(|cache| cache.scale != self.scale)
            {
                self.typography = Some(Typography::new(self.scale)?);
            }
            if self
                .surface
                .as_ref()
                .is_none_or(|s| s.size() != (width, height))
            {
                self.surface = Some(Surface::new(width, height)?);
            }
            let key = (
                width,
                height,
                progress.to_bits(),
                self.scale.to_bits(),
                self.focused,
                banner.to_bits(),
            );
            // Expired texts are never drawn, even if their timer slept with the machine.
            if self.settings.modules.clipboard_visible() {
                self.clipboard.history.prune(timer_view::now());
            }
            let items = self.list_rows();
            let locked = self.privacy_locked();
            let paged = self.list_paged();
            let list = self.list_content();
            if self.render_key != Some(key) {
                if let (Some(surface), Some(typography)) = (&mut self.surface, &self.typography) {
                    if banner_shown {
                        let alert = self.alerts.center.current().filter(|_| banner >= 1.0);
                        surface.draw_banner(
                            radius,
                            self.scale,
                            typography,
                            alert,
                            self.alerts.locked,
                        )?;
                    } else if progress >= 1.0 && !self.transition.active() {
                        self.navigation.items = items;
                        self.navigation.locked = locked;
                        self.navigation.paged = paged;
                        if self.settings.modules.media_visible() {
                            surface.draw_media(
                                radius,
                                self.scale,
                                self.focused,
                                typography,
                                &self.media_view,
                            )?;
                        } else if self.settings.modules.launcher_visible() {
                            surface.draw_shell(radius, self.scale, self.focused, typography)?;
                        } else if self.settings.modules.system_visible() {
                            surface.draw_system(
                                radius,
                                self.scale,
                                self.focused,
                                typography,
                                &self.system.monitor.readings,
                                self.settings.indicators.0,
                            )?;
                        } else if self.settings.modules.timer_visible() {
                            surface.draw_timer(
                                radius,
                                self.scale,
                                self.focused,
                                typography,
                                &self.timer.model,
                                timer_view::now(),
                            )?;
                        } else {
                            // Home tiles and list pages share the same plain shell.
                            surface.draw_shell(radius, self.scale, self.focused, typography)?;
                        }
                        surface.draw_navigation(
                            self.scale,
                            typography,
                            self.settings.modules,
                            &self.navigation,
                            &self.timer.model,
                        )?;
                        if self.settings.modules.launcher_visible() {
                            surface.draw_launcher_content(
                                self.scale,
                                typography,
                                &self.launcher,
                            )?;
                        }
                        if let Some(content) = &list {
                            surface.draw_list_content(self.scale, typography, content)?;
                        }
                    } else if let Some(live) = self.live.shown.as_ref().filter(|_| progress <= 0.0)
                    {
                        surface.draw_live(radius, self.scale, self.focused, typography, live)?;
                    } else {
                        // Animate the shell only: legacy placeholder labels must not flash
                        // before the media content becomes available at settled geometry.
                        surface.draw(radius, self.scale, 0.0, self.focused, typography)?;
                    }
                    surface.present(self.hwnd, x, y)?;
                    self.render_key = Some(key);
                }
            } else if (old_bounds.left != x || old_bounds.top != y)
                && SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if !self.transition.active() && !self.alerts.banner.active() {
                KillTimer(self.hwnd, FRAME);
            }
            self.timer_schedule()?;
            self.media_timer();
        }
        Ok(())
    }

    fn environment(&mut self) {
        // SAFETY: handle queries only, no foreign pointers are dereferenced.
        unsafe {
            let foreground = GetForegroundWindow();
            // Our own full-screen player must not count as someone else's full screen.
            if foreground == self.hwnd
                || (!self.ambient.window.is_null() && foreground == self.ambient.window)
            {
                return;
            }
            let primary = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut rect = RECT::default();
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut name = [0u16; 64];
            GetClassNameW(foreground, name.as_mut_ptr(), 64);
            let class =
                String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(64)]);
            let shell = matches!(
                class.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            );
            let fullscreen = !foreground.is_null()
                && !shell
                && IsIconic(foreground) == 0
                && IsZoomed(foreground) == 0
                && MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) == primary
                && GetWindowRect(foreground, &mut rect) != 0
                && GetMonitorInfoW(primary, &mut info) != 0
                && rect.left <= info.rcMonitor.left
                && rect.top <= info.rcMonitor.top
                && rect.right >= info.rcMonitor.right
                && rect.bottom >= info.rcMonitor.bottom
                && (GetWindowLongW(foreground, GWL_STYLE) as u32 & WS_CAPTION == 0);
            self.visibility.fullscreen = fullscreen;
            let result = self.synchronize_visibility();
            self.record(result);
        }
    }

    fn record(&mut self, result: io::Result<()>) {
        if let Err(error) = result {
            self.error = Some(error);
            unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            }
        }
    }

    /// The tray and context menu: the frequent actions, the rest in submenus. Command
    /// identifiers are stable; the benches and the inspector post them.
    fn build_menu(&self) -> Option<HMENU> {
        use island_core::modules::ModuleId;
        // Opening and switching commands, in the order of the home tiles.
        const PAGES: [usize; 6] = [12, 14, 16, 18, 21, 23];
        const SWITCHES: [usize; 6] = [13, 15, 17, 19, 22, 24];
        let item = |menu: HMENU, id: usize, text: &str, flags: u32| {
            let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            // SAFETY: a menu built here; Windows copies the text.
            unsafe {
                AppendMenuW(menu, MF_STRING | flags, id, text.as_ptr());
            }
        };
        let line = |menu: HMENU| {
            // SAFETY: a menu built here.
            unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
        };
        // SAFETY: four local menus; the submenus belong to the first once attached.
        unsafe {
            let [menu, pages, modules, position] = [(); 4].map(|_| CreatePopupMenu());
            if [menu, pages, modules, position].iter().any(|m| m.is_null()) {
                for m in [menu, pages, modules, position] {
                    DestroyMenu(m);
                }
                return None;
            }
            let open = if self.transition.expanded {
                "Replier l'encoche"
            } else {
                "Ouvrir l'encoche"
            };
            item(menu, 1, open, 0);
            if self.visibility.manual {
                item(menu, 5, "Afficher l'encoche", 0);
            } else {
                item(menu, 6, "Masquer temporairement", 0);
            }
            line(menu);
            item(pages, 11, "Accueil", 0);
            for (index, (id, .., name)) in island_ui::navigation::TILES.into_iter().enumerate() {
                let on = self.settings.modules.enabled(id);
                item(pages, PAGES[index], name, if on { 0 } else { MF_GRAYED });
                let label = match id {
                    // Turning it on asks first; turning it off erases what was kept.
                    ModuleId::Clipboard if on => "Presse-papiers (décocher efface l'historique)",
                    ModuleId::Clipboard => "Presse-papiers…",
                    _ => name,
                };
                item(
                    modules,
                    SWITCHES[index],
                    label,
                    if on { MF_CHECKED } else { 0 },
                );
            }
            let shown = island_ui::navigation::page_index(self.settings.modules.page)
                .map_or(0, |index| index as u32 + 1);
            CheckMenuRadioItem(pages, 0, 6, shown, MF_BYPOSITION);
            AppendMenuW(menu, MF_POPUP, pages as usize, w!("Aller à"));
            AppendMenuW(menu, MF_POPUP, modules as usize, w!("Modules actifs"));
            if self.settings.modules.media_enabled {
                line(menu);
                item(menu, 10, "Choisir le lecteur…", 0);
                if self.media_view.snapshot.active().is_some() {
                    item(menu, 25, "Musique en grand écran", 0);
                }
            }
            line(menu);
            item(position, 8, "Déplacer à la souris", 0);
            item(position, 7, "Recentrer en haut de l'écran", 0);
            AppendMenuW(menu, MF_POPUP, position as usize, w!("Position"));
            item(menu, 20, "Réglages…", 0);
            line(menu);
            item(menu, 2, "Quitter", 0);
            SetMenuDefaultItem(menu, 1, 0);
            Some(menu)
        }
    }

    fn menu(&mut self) {
        self.close_popover(false);
        let Some(menu) = self.build_menu() else {
            return;
        };
        // SAFETY: menu is destroyed locally; nested messages use try_borrow_mut.
        unsafe {
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            let _skin = dark_menu::apply(menu);
            self.remember_foreground();
            SetForegroundWindow(self.hwnd);
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            if !self.command(command as usize) && !self.transition.expanded {
                self.release_keyboard_focus(true);
            }
        }
    }

    fn command(&mut self, command: usize) -> bool {
        let result = match command {
            1 => {
                if self.visibility.manual {
                    self.visibility.manual = false;
                    self.environment();
                }
                self.synchronize_visibility().and_then(|_| {
                    if self.hidden {
                        Ok(())
                    } else {
                        self.toggle_explicit()
                    }
                })
            }
            2 => {
                unsafe {
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
                Ok(())
            }
            5 => self.show_compact(false),
            6 => {
                self.release_keyboard_focus(true);
                self.visibility.manual = true;
                self.synchronize_visibility()
            }
            7 => self.show_compact(true),
            8 => self
                .show_compact(false)
                .map(|_| {
                    if !self.hidden {
                        self.focus_for_explicit_open();
                        self.move_armed = true;
                    }
                })
                // Armed after the frame: the island must stop passing clicks to be dragged.
                .and_then(|_| self.click_through_sync()),
            10 => {
                self.media_menu();
                Ok(())
            }
            11 | 12 | 14 | 16 | 18 | 21 | 23 => {
                let action = if command == 11 {
                    island_ui::navigation::Action::Home
                } else if command == 12 {
                    island_ui::navigation::Action::OpenMedia
                } else if command == 14 {
                    island_ui::navigation::Action::OpenTimer
                } else if command == 18 {
                    island_ui::navigation::Action::OpenSystem
                } else if command == 21 {
                    island_ui::navigation::Action::OpenClipboard
                } else if command == 23 {
                    island_ui::navigation::Action::OpenFiles
                } else {
                    island_ui::navigation::Action::OpenLauncher
                };
                let result = self.navigation_action(action);
                self.record(result);
                if !self.transition.expanded && !self.hidden {
                    self.command(1);
                }
                if matches!(command, 21 | 23) && self.transition.expanded {
                    self.privacy_prompt();
                }
                return true;
            }
            25 => self.ambient_open(true),
            13 => self.navigation_action(island_ui::navigation::Action::ToggleMedia),
            15 => self.navigation_action(island_ui::navigation::Action::ToggleTimer),
            17 => self.navigation_action(island_ui::navigation::Action::ToggleLauncher),
            19 => self.navigation_action(island_ui::navigation::Action::ToggleSystem),
            20 => self.settings_open(),
            22 => self.navigation_action(island_ui::navigation::Action::ToggleClipboard),
            24 => self.navigation_action(island_ui::navigation::Action::ToggleFiles),
            _ => return false,
        };
        self.record(result);
        true
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.ambient_close();
        self.lock_shutdown();
        if !self.hwnd.is_null() {
            // SAFETY: our window; harmless if the registration failed.
            unsafe {
                WTSUnRegisterSessionNotification(self.hwnd);
            }
        }
        settings_window::close();
        launcher_editor::close();
        drop(self.launcher.worker.take());
        self.clipboard_shutdown();
        self.shelf_shutdown();
        self.alerts_stop();
        self.close_popover(false);
        // SAFETY: hooks removed before state/window is released; all resources owned here.
        unsafe {
            KillTimer(self.hwnd, FRAME);
            KillTimer(self.hwnd, timer_view::WAKE);
            self.system_stop_timer();
            drop(self.system.worker.take());
            self.stop_media_timer();
            drop(self.media_worker.take());
            KillTimer(self.hwnd, SHELL_RECOVERY);
            drop(self.writer.take());
            if self.hotkey {
                UnregisterHotKey(self.hwnd, HOTKEY_ID);
            }
            self.click_through_stop();
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            for hook in self.events.drain(..) {
                UnhookWinEvent(hook);
            }
            if !self.tray.hWnd.is_null() {
                Shell_NotifyIconW(NIM_DELETE, &self.tray);
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: MSLLHOOKSTRUCT is valid only during HC_ACTION callback. Never consume input.
    unsafe {
        if code == HC_ACTION as i32
            && matches!(
                wp as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            )
        {
            let point = (*(lp as *const MSLLHOOKSTRUCT)).pt;
            APP.with(|cell| {
                if let Ok(state) = cell.try_borrow()
                    && let Some(app) = state.as_ref()
                    && distance(
                        (point.x - app.bounds.left) as f64,
                        (point.y - app.bounds.top) as f64,
                        (app.bounds.right - app.bounds.left) as f64,
                        (app.bounds.bottom - app.bounds.top) as f64,
                        app.radius,
                    ) > 0.0
                    && app.moving.is_none()
                    && !app.popup_contains(point)
                {
                    PostMessageW(app.hwnd, OUTSIDE, 0, 0);
                }
            });
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

unsafe extern "system" fn win_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: post only; no synchronous cross-process work inside the callback.
    unsafe {
        if event != EVENT_OBJECT_LOCATIONCHANGE
            || (object == OBJID_WINDOW && hwnd == GetForegroundWindow())
        {
            let target = WINDOW.load(Ordering::Relaxed) as HWND;
            if !target.is_null() {
                PostMessageW(target, ENVIRONMENT, 0, 0);
            }
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: called by Windows for this class on the UI thread; RefCell prevents reentrant aliasing.
    unsafe {
        if matches!(msg, launcher::CHANGED | launcher_editor::SUBMIT) {
            LAUNCHER_PENDING.set(true);
            apply_pending_launcher();
            return 0;
        }
        // Frequent while the pointer moves: handled first, and never queued if App is busy.
        if msg == WM_INPUT {
            APP.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut()
                    && let Some(app) = state.as_mut()
                {
                    app.raw_mouse(lp as _);
                }
            });
            // Required so that Windows releases the report.
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg == WM_CLIPBOARDUPDATE || msg == clipboard_view::CHANGED {
            let bit = if msg == WM_CLIPBOARDUPDATE { 1 } else { 2 };
            CLIPBOARD_PENDING.set(CLIPBOARD_PENDING.get() | bit);
            apply_pending_clipboard();
            return 0;
        }
        if msg == WM_DROPFILES {
            accept_drop(wp as HDROP);
            apply_pending_shelf();
            return 0;
        }
        if msg == shelf_view::CHANGED {
            SHELF_PENDING.set(true);
            apply_pending_shelf();
            return 0;
        }
        if msg == shelf_view::PICK {
            pick_files(wp != 0);
            return 0;
        }
        if msg == settings_window::SUBMIT {
            SETTINGS_PENDING.set(true);
            apply_pending_settings();
            return 0;
        }
        if msg == system_worker::CHANGED {
            SYSTEM_PENDING.set(true);
            apply_pending_system();
            return 0;
        }
        if msg == WM_POWERBROADCAST {
            let event = match wp as u32 {
                PBT_APMPOWERSTATUSCHANGE => 1,
                PBT_APMRESUMEAUTOMATIC => 2,
                _ => 0,
            };
            POWER_PENDING.set(POWER_PENDING.get().max(event));
            apply_pending_system();
        }
        if msg == WM_POWERBROADCAST || (msg == WM_TIMER && wp == timer_view::WAKE) {
            TIMER_PENDING.set(true);
            apply_pending_timer();
            return if msg == WM_POWERBROADCAST { 1 } else { 0 };
        }
        if msg == MEDIA_CHANGED {
            MEDIA_PENDING.set(true);
            apply_pending_media();
            return 0;
        }
        if msg != 0 && msg == SHELL_MESSAGE.get() {
            SHELL_PENDING.set(true);
            apply_pending_shell();
            return 0;
        }
        match msg {
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                CAPTURE_LOST.set(true);
                apply_capture_lost();
                return 0;
            }
            WM_KEYDOWN if wp == VK_ESCAPE as usize && GetFocus() == hwnd => {
                // Accept only input delivered to this focused window. A native call can
                // reenter while APP is borrowed: one coalesced cancellation survives it.
                ESCAPE_PENDING.set(true);
                apply_pending_escape();
                return 0;
            }
            // Sent while a menu is open, when APP is borrowed.
            WM_MEASUREITEM | WM_DRAWITEM | WM_MENUCHAR => {
                if let Some(result) = dark_menu::message(msg, wp, lp) {
                    return result;
                }
            }
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut paint);
                EndPaint(hwnd, &paint);
                return 0;
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                return 0;
            }
            WM_QUERYENDSESSION => return 1,
            WM_ENDSESSION if wp != 0 => {
                // Windows may end the process before the loop does: restore right now.
                APP.with(|cell| {
                    if let Ok(mut state) = cell.try_borrow_mut()
                        && let Some(app) = state.as_mut()
                    {
                        app.lock_shutdown();
                    }
                });
                PostQuitMessage(0);
                return 0;
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                PostMessageW(hwnd, ENVIRONMENT, 1, 0);
                return 0;
            }
            _ => {}
        }
        let handled = APP.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(app) = state.as_mut() else {
                return false;
            };
            match msg {
                m if popover::is_event(m)=>{let result=app.popup_event(m,wp as HWND,lp);app.record(result);}
                WM_COMMAND if lp == 0 && wp >> 16 == 0 => return app.command(wp),
                WM_LBUTTONDOWN => {
                    app.suppress_release=false;
                    app.hover_press();
                    if app.popover.is_some() {app.close_popover(false);app.suppress_release=true;}
                    else if app.move_armed || GetKeyState(VK_CONTROL as i32)<0 {
                        let mut point=POINT::default();
                        if GetCursorPos(&mut point)!=0 { let result=app.begin_move([point.x,point.y]); app.record(result); }
                    } else {app.media_pointer(Some(lp),true);}
                }
                WM_MOUSEMOVE if app.moving.is_some() => {
                    let mut point=POINT::default();
                    if GetCursorPos(&mut point)!=0 {let result=app.move_pointer([point.x,point.y]);app.record(result);}
                }
                WM_SETCURSOR if app.move_armed || app.moving.is_some() => {SetCursor(LoadCursorW(null_mut(),IDC_SIZEALL));return true;}
                WM_MOUSEMOVE => { app.media_pointer(Some(lp),false); app.hover_move(); }
                WM_MOUSEWHEEL => app.navigation_wheel((wp >> 16) as u16 as i16),
                WM_MOUSELEAVE => { app.media_pointer(None,false); app.hover_leave(); }
                WM_LBUTTONUP => {
                    if app.moving.is_some() { let result=app.finish_move(true);app.record(result); }
                    else {
                        let pinned = app.hover_release();
                        if !app.suppress_release && !app.media_click(lp) {
                            if pinned {
                                // Opened by hovering: this click keeps it, with the keyboard.
                                app.focus_for_explicit_open();
                                let result=app.frame();app.record(result);
                            } else {
                                app.live_open();
                                app.alerts_click();
                                let result=app.toggle_explicit();app.record(result);
                            }
                        }
                    }
                    app.suppress_release=false;
                }
                OUTSIDE if app.moving.is_none() && !app.privacy_pending() => {
                    app.move_armed=false;
                    app.release_keyboard_focus(false);
                    let result=app.set_expanded(false); app.record(result);
                }
                WM_HOTKEY if wp==HOTKEY_ID as usize => {app.command(if app.visibility.manual {5}else{6});}
                SAVE_FAILED => {app.mode_error=Some("Impossible de sauvegarder la position. Elle reste utilisable pour cette session.".into());}
                WM_TIMER if media_view::is_tick(wp) => {let result=app.media_tick();app.record(result);}
                WM_TIMER if wp==media_view::FEEDBACK_TIMER=>{let result=app.media_feedback_tick();app.record(result);}
                WM_KEYDOWN if GetFocus()==hwnd && app.settings.modules.launcher_visible() && matches!(wp as u16, VK_RETURN | VK_SPACE) && lp & (1 << 30) != 0 => {}
                WM_KEYDOWN if GetFocus()==hwnd && app.media_key(wp as u16) => {}
                WM_KEYDOWN if GetFocus() == hwnd => match wp as u16 {
                    VK_RETURN | VK_SPACE => {
                        let result = app.toggle_explicit();
                        app.record(result);
                    }
                    _ => return false,
                },
                WM_ACTIVATE => {
                    if wp as u16 == WA_INACTIVE as u16 {
                        app.return_focus = null_mut();
                        app.move_armed=false;
                        CAPTURE_LOST.set(true);
                    }
                    // DefWindowProc sets keyboard focus on activation. Do not swallow it.
                    return false;
                }
                WM_SETFOCUS | WM_KILLFOCUS => {
                    app.focused = msg == WM_SETFOCUS;
                    let result = app.frame();
                    app.record(result);
                }
                WM_TIMER if wp == system_view::WAKE => app.system_tick(),
                WM_TIMER if wp == alerts_view::ALERT => {let result=app.alerts_tick();app.record(result);}
                privacy_view::ANSWERED => {let answer=privacy_view::Answer::from_code(lp);let result=app.privacy_answered(wp,answer);app.record(result);}
                WM_TIMER if wp == privacy_view::EXPIRY => {let result=app.privacy_expire();app.record(result);}
                WM_TIMER if wp == clipboard_view::EXPIRY => {let result=app.clipboard_expire();app.record(result);}
                WM_WTSSESSION_CHANGE => {
                    match wp as u32 {
                        WTS_SESSION_LOCK => {
                            app.ambient_close();
                            let result=app.privacy_lock();app.record(result);
                        }
                        WTS_SESSION_UNLOCK => {
                            app.environment();
                            let result=app.alerts_unlocked();app.record(result);
                        }
                        _ => {}
                    }
                }
                WM_TIMER if wp == alerts_view::PADLOCK => {let result=app.padlock_tick();app.record(result);}
                WM_TIMER if wp == ambient_view::AMBIENT => {let result=app.ambient_tick();app.record(result);}
                WM_TIMER if wp == lock_cover::TIMER => {let result=app.lock_tick();app.record(result);}
                lock_cover::DONE => app.lock_done(),
                ambient_view::CLOSE => { app.ambient_close(); let result=app.ambient_sync();app.record(result); }
                WM_TIMER if wp == live_view::HOVER => {let result=app.hover_tick();app.record(result);}
                WM_TIMER if wp == live_view::LIVE => {let result=app.frame();app.record(result);}
                WM_TIMER if wp == FRAME => {
                    let result = app.frame();
                    app.record(result);
                }
                WM_TIMER if wp == SHELL_RECOVERY => app.restore_shell(),
                ENVIRONMENT => {
                    if wp == 1 {
                        app.close_popover(false);
                        let result = app.frame();
                        app.record(result);
                    }
                    app.environment();
                }
                WM_CONTEXTMENU => app.menu(),
                WAKE => {
                    if !app.transition.expanded {
                        app.command(1);
                    }
                }
                TRAY => match lp as u32 {
                    WM_RBUTTONUP | WM_CONTEXTMENU => app.menu(),
                    WM_LBUTTONUP => {
                        app.command(5);
                    }
                    _ => {}
                },
                _ => return false,
            }
            true
        });
        apply_pending_escape();
        apply_capture_lost();
        apply_pending_shell();
        apply_pending_media();
        apply_pending_timer();
        apply_pending_launcher();
        apply_pending_system();
        apply_pending_clipboard();
        apply_pending_shelf();
        apply_pending_settings();
        if handled {
            0
        } else {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

fn apply_pending_shell() {
    if !SHELL_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        if let Some(app) = state.as_mut() {
            SHELL_PENDING.set(false);
            app.schedule_shell_recovery();
        }
    });
}

fn apply_pending_media() {
    if !MEDIA_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            MEDIA_PENDING.set(false);
            let result = app.media_changed();
            app.record(result);
        }
    });
}
fn apply_pending_system() {
    if !SYSTEM_PENDING.get() && POWER_PENDING.get() == 0 {
        return;
    }
    APP.with(|cell| {
        // A native menu keeps App borrowed: the flags survive until the outer dispatch ends.
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            let power = POWER_PENDING.replace(0);
            if power != 0 {
                app.system_power(power == 2);
                if power == 2 {
                    let result = app.clipboard_expire();
                    app.record(result);
                    let result = app.privacy_lock();
                    app.record(result);
                }
                let result = app.alerts_power();
                app.record(result);
            }
            if SYSTEM_PENDING.replace(false) {
                let result = app.system_changed();
                app.record(result);
            }
        }
    });
}

fn apply_pending_clipboard() {
    if CLIPBOARD_PENDING.get() == 0 {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            let pending = CLIPBOARD_PENDING.replace(0);
            if pending & 1 != 0 {
                app.clipboard_update();
            }
            if pending & 2 != 0 {
                let result = app.clipboard_changed();
                app.record(result);
            }
        }
    });
}

/// Copies the dropped paths at once; the handle is released before anything else.
fn accept_drop(drop: HDROP) {
    // SAFETY: the handle comes from WM_DROPFILES and is finished exactly once here.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        for index in 0..count.min(shelf_view::BATCH as u32) {
            let length = DragQueryFileW(drop, index, null_mut(), 0) as usize;
            let mut buffer = vec![0u16; length + 1];
            let copied = DragQueryFileW(drop, index, buffer.as_mut_ptr(), buffer.len() as u32);
            if copied as usize == length
                && let Ok(path) = String::from_utf16(&buffer[..length])
            {
                ADDED.with(|list| list.borrow_mut().push(path));
            }
        }
        DragFinish(drop);
    }
}

/// Runs the modal file dialog while App is free, so the island keeps animating.
fn pick_files(folders: bool) {
    if PICKING.replace(true) {
        return;
    }
    let result = shelf_view::pick(folders);
    PICKING.set(false);
    match result {
        Ok(paths) => {
            ADDED.with(|list| list.borrow_mut().extend(paths));
            apply_pending_shelf();
        }
        Err(error) => diagnostic(&format!("file dialog unavailable: {error}")),
    }
}

fn apply_pending_shelf() {
    if !SHELF_PENDING.get() && ADDED.with(|list| list.borrow().is_empty()) {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            let added = ADDED.with(|list| std::mem::take(&mut *list.borrow_mut()));
            app.shelf_add(added);
            if SHELF_PENDING.replace(false) {
                let result = app.shelf_changed();
                app.record(result);
            }
        }
    });
}

fn apply_pending_settings() {
    if !SETTINGS_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            SETTINGS_PENDING.set(false);
            let result = app.settings_request();
            app.record(result);
        }
    });
}

fn apply_pending_launcher() {
    if !LAUNCHER_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            LAUNCHER_PENDING.set(false);
            let result = app
                .launcher_save_editor()
                .and_then(|_| app.launcher_changed());
            app.record(result);
        }
    });
}

fn apply_pending_timer() {
    if !TIMER_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
        {
            // Reentrant native menus may dispatch power/timer messages while App is
            // borrowed. Coalesce one wake, then reconcile after the outer dispatch.
            TIMER_PENDING.set(false);
            let result = app.timer_tick();
            app.record(result);
        }
    });
}

fn apply_capture_lost() {
    if !CAPTURE_LOST.get() {
        return;
    }
    APP.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        CAPTURE_LOST.set(false);
        if let Some(app) = state.as_mut() {
            let result = app.finish_move(false);
            app.record(result);
        }
    });
}

fn show_pending_mode_error() {
    let message = APP.with(|cell| {
        cell.borrow_mut()
            .as_mut()
            .and_then(|app| app.mode_error.take())
    });
    if let Some(message) = message {
        show_error(&message);
    }
}

fn apply_pending_escape() {
    if !ESCAPE_PENDING.get() {
        return;
    }
    APP.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return; // The outer callback drains it after releasing its borrow.
        };
        ESCAPE_PENDING.set(false);
        if let Some(app) = state.as_mut() {
            if app.moving.is_some() || app.move_armed {
                app.move_armed = false;
                let result = app
                    .finish_move(false)
                    .and_then(|_| app.click_through_sync());
                app.record(result);
                if !app.transition.expanded {
                    app.release_keyboard_focus(true);
                }
                return;
            }
            // Commit the reversal before an activation call can reenter or wait on
            // another window. Returning focus must not postpone the close request.
            let result = app.set_expanded(false);
            app.record(result);
            let was_focused = app.focused;
            app.release_keyboard_focus(true);
            if was_focused != app.focused && !app.transition.active() {
                let result = app.frame();
                app.record(result);
            }
        }
    });
}

unsafe fn make_icon() -> io::Result<HICON> {
    // The program's own icon at the size the notification area wants. Test builds carry
    // no resources: they get the pill drawn below.
    // SAFETY: resource 1 of this module; a successful load is destroyed with the app.
    let own = unsafe {
        LoadImageW(
            GetModuleHandleW(null_mut()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
    };
    if !own.is_null() {
        return Ok(own as HICON);
    }
    // SAFETY: 32x32 monochrome mask and BGRA pixels live through CreateIcon, which copies them.
    unsafe {
        let mask = [0u8; 128];
        let mut pixels = [0u32; 1024];
        for y in 0..32 {
            for x in 0..32 {
                if distance(x as f64, y as f64 - 8.0, 32.0, 16.0, 8.0) <= 0.0 {
                    pixels[y * 32 + x] = 0xffaeb1bc;
                }
            }
        }
        let icon = CreateIcon(
            GetModuleHandleW(null_mut()),
            32,
            32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr().cast(),
        );
        if icon.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(icon)
        }
    }
}

pub fn run() -> io::Result<()> {
    diagnostic("run entered");
    // SAFETY: entry point owns all windows/hooks on this thread. Cleanup precedes return.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex = CreateMutexW(std::ptr::null(), 0, w!("Local\\Galet.Native"));
        let mutex_error = GetLastError();
        diagnostic(&format!("mutex={mutex:?} last_error={mutex_error}"));
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        if mutex_error == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            // Launching again means "show me the island", not "do nothing".
            let running = FindWindowW(CLASS, std::ptr::null());
            if !running.is_null() {
                PostMessageW(running, WAKE, 0, 0);
            }
            return Ok(());
        }
        let instance = GetModuleHandleW(null_mut());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            let e = io::Error::last_os_error();
            CloseHandle(mutex);
            return Err(e);
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS,
            w!("Galet — ouvrir ou replier"),
            WS_POPUP,
            0,
            0,
            island_ui::COMPACT.0,
            island_ui::COMPACT.1,
            null_mut(),
            null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            let e = io::Error::last_os_error();
            UnregisterClassW(CLASS, instance);
            CloseHandle(mutex);
            return Err(e);
        }
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        diagnostic(&format!("window={hwnd:?}"));
        // Isolated sessions (tests, benches) are never greeted.
        settings_window::adopt_former_autostart();
        let first_run = settings_window::autostart_allowed()
            && preferences::path().is_ok_and(|path| !path.exists());
        let result = match App::new(hwnd) {
            Ok(app) => {
                diagnostic("app created");
                let hidden = app.hidden;
                APP.with(|cell| *cell.borrow_mut() = Some(app));
                if !hidden {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                apply_pending_shell();
                show_pending_mode_error();
                if first_run {
                    welcome();
                }
                let mut message = MSG::default();
                let mut result = Ok(());
                loop {
                    let status = GetMessageW(&mut message, null_mut(), 0, 0);
                    if status == 0 {
                        diagnostic("WM_QUIT received");
                        break;
                    }
                    if status == -1 {
                        result = Err(io::Error::last_os_error());
                        break;
                    }
                    if launcher_editor::route(&message) || settings_window::route(&message) {
                        continue;
                    }
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                    apply_pending_escape();
                    apply_capture_lost();
                    apply_pending_shell();
                    apply_pending_media();
                    apply_pending_system();
                    apply_pending_clipboard();
                    apply_pending_shelf();
                    apply_pending_settings();
                    show_pending_mode_error();
                }
                APP.with(|cell| {
                    if let Some(mut app) = cell.borrow_mut().take()
                        && let Some(error) = app.error.take()
                    {
                        result = Err(error);
                    }
                });
                result
            }
            Err(e) => Err(e),
        };
        diagnostic(&format!("run result={result:?}"));
        WINDOW.store(0, Ordering::Relaxed);
        ESCAPE_PENDING.set(false);
        CAPTURE_LOST.set(false);
        SHELL_PENDING.set(false);
        MEDIA_PENDING.set(false);
        SYSTEM_PENDING.set(false);
        POWER_PENDING.set(0);
        CLIPBOARD_PENDING.set(0);
        SHELF_PENDING.set(false);
        ADDED.with(|list| list.borrow_mut().clear());
        SETTINGS_PENDING.set(false);
        SHELL_MESSAGE.set(0);
        DestroyWindow(hwnd);
        UnregisterClassW(CLASS, instance);
        CloseHandle(mutex);
        result
    }
}

const WELCOME: &str = "Galet est lancé, en haut au centre de l’écran.\n\n\
• L’ouvrir : posez la souris dessus sans bouger, environ une seconde.\n\
• Fermé, il laisse passer vos clics vers la fenêtre située derrière.\n\
• Menu, réglages et Quitter : clic droit sur son icône près de l’horloge. \
Si vous ne la voyez pas, elle est derrière la flèche ^.\n\
• Le lancer avec Windows : Réglages › Général.";

/// Once, on the very first launch. On its own thread: the island stays usable meanwhile.
fn welcome() {
    let _ = std::thread::Builder::new()
        .name("island-welcome".into())
        .spawn(|| {
            let text: Vec<u16> = WELCOME.encode_utf16().chain(Some(0)).collect();
            // SAFETY: NUL-terminated strings valid for synchronous MessageBoxW; no owner.
            unsafe {
                MessageBoxW(
                    null_mut(),
                    text.as_ptr(),
                    w!("Bienvenue dans Galet"),
                    MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
                );
            }
        });
}

pub fn show_error(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    // SAFETY: null terminated strings valid for synchronous MessageBoxW.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            w!("Galet — erreur"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod keyboard_tests {
    use super::*;

    #[test]
    fn the_menu_stays_short_and_reflects_the_modules() {
        use island_core::modules::ModuleId;
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let mut app = App::for_window(null_mut());
        app.settings.modules.set_enabled(ModuleId::Timer, false);
        let menu = app.build_menu().unwrap();
        // SAFETY: a menu built for this test and destroyed below, never shown.
        unsafe {
            // Eight entries and four separators at the first level.
            assert_eq!(GetMenuItemCount(menu), 12);
            let state = |id: u32| GetMenuState(menu, id, MF_BYCOMMAND);
            for id in (10..=24).chain([1, 2, 6, 7, 8]) {
                assert_ne!(state(id), u32::MAX, "command {id} is missing");
            }
            // Shown only while there is something to show.
            assert_eq!(state(25), u32::MAX);
            assert_eq!(state(5), u32::MAX);
            assert_ne!(state(14) & MF_GRAYED, 0);
            assert_eq!(state(15) & MF_CHECKED, 0);
            assert_ne!(state(13) & MF_CHECKED, 0);
            DestroyMenu(menu);
        }
    }

    #[test]
    fn tray_recovery_survives_reentrancy_and_stops_retrying() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Only our hidden test HWND and temporary tray icon. No broadcast or Explorer restart.
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = w!("Galet.Test.TrayRecovery");
            let descriptor = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&descriptor), 0);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                class,
                WS_POPUP,
                0,
                0,
                172,
                32,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let message = RegisterWindowMessageW(w!("TaskbarCreated"));
            assert_ne!(message, 0);
            let mut app = App::for_window(hwnd);
            app.hidden = true;
            app.visibility.manual = true;
            SHELL_MESSAGE.set(message);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            let outcome = std::panic::catch_unwind(|| {
                APP.with(|cell| {
                    let _borrow = cell.borrow_mut();
                    SendMessageW(hwnd, message, 0, 0);
                });
                SendMessageW(hwnd, WM_NULL, 0, 0);
                APP.with(|cell| {
                    assert!(
                        cell.borrow().as_ref().unwrap().shell_retry_pending,
                        "reentrant TaskbarCreated was lost"
                    )
                });
                // A second notification must coalesce rather than reset the recovery.
                SendMessageW(hwnd, message, 0, 0);
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    app.icon = make_icon().unwrap();
                    app.tray.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                    app.tray.hWnd = hwnd;
                    app.tray.uID = 73;
                    app.tray.uFlags = NIF_ICON | NIF_MESSAGE;
                    app.tray.hIcon = app.icon;
                    app.tray.uCallbackMessage = TRAY;
                    assert_ne!(Shell_NotifyIconW(NIM_ADD, &app.tray), 0);
                    assert_ne!(Shell_NotifyIconW(NIM_DELETE, &app.tray), 0);
                    assert_eq!(Shell_NotifyIconW(NIM_MODIFY, &app.tray), 0);
                });
                SendMessageW(hwnd, WM_TIMER, SHELL_RECOVERY, 0);
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert!(!app.shell_retry_pending && app.mode_error.is_none());
                    assert_eq!(app.shell_attempts, 1);
                    assert_ne!(
                        Shell_NotifyIconW(NIM_MODIFY, &app.tray),
                        0,
                        "our removed icon must be restored"
                    );
                });
                SendMessageW(hwnd, WM_TIMER, SHELL_RECOVERY, 0);
                APP.with(|cell| assert_eq!(cell.borrow().as_ref().unwrap().shell_attempts, 1));
                // Simulate API rejection with invalid data, leaving Explorer untouched.
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    assert_ne!(Shell_NotifyIconW(NIM_DELETE, &app.tray), 0);
                    // cbSize=0 is accepted by some Shell versions; use a verified
                    // invalid owner HWND instead of relying on size validation.
                    app.tray.hWnd = 1usize as HWND;
                    assert_eq!(IsWindow(app.tray.hWnd), 0);
                    assert_eq!(Shell_NotifyIconW(NIM_ADD, &app.tray), 0);
                });
                SendMessageW(hwnd, message, 0, 0);
                for _ in 0..3 {
                    SendMessageW(hwnd, WM_TIMER, SHELL_RECOVERY, 0);
                }
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert!(!app.shell_retry_pending && app.mode_error.is_some());
                    assert_eq!(app.shell_attempts, 3);
                    assert!(app.mouse.is_null());
                });
                // The existing outside-click hook must disappear on every collapse.
                // Hidden test HWND: no paint/input injection; hook exists only within this block.
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    for _ in 0..10 {
                        app.set_expanded(true).unwrap();
                        assert!(!app.mouse.is_null());
                        app.set_expanded(false).unwrap();
                        assert!(app.mouse.is_null());
                    }
                });
                SendMessageW(hwnd, WM_TIMER, SHELL_RECOVERY, 0);
                APP.with(|cell| assert_eq!(cell.borrow().as_ref().unwrap().shell_attempts, 3));
            });
            APP.with(|cell| drop(cell.borrow_mut().take()));
            SHELL_MESSAGE.set(0);
            SHELL_PENDING.set(false);
            DestroyWindow(hwnd);
            UnregisterClassW(class, instance);
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
        }
    }

    #[test]
    fn native_activation_focus_and_local_escape() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Hidden windows on this test thread only: no foreground request, global hook,
        // input injection, tray icon or user-window activation. Exercise the real wndproc.
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = w!("Galet.Test.KeyboardFocus");
            let descriptor = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&descriptor), 0);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                class,
                WS_POPUP,
                0,
                0,
                176,
                34,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let mut app = App::for_window(hwnd);
            app.hidden = true; // No drawing/timer/hook for this keyboard dispatch test.
            app.transition.set(true, 0.0, false);
            APP.with(|cell| *cell.borrow_mut() = Some(app));

            let outcome = std::panic::catch_unwind(|| {
                assert_eq!(
                    SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0),
                    MA_NOACTIVATE as isize
                );
                SetFocus(null_mut());
                SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                APP.with(|cell| assert!(cell.borrow().as_ref().unwrap().transition.expanded));

                // Power/wake messages dispatched by a nested native menu must be
                // retained, just like local Escape, rather than lost to RefCell.
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    app.timer
                        .model
                        .configure(Default::default(), island_core::timer::Mode::Pomodoro);
                    app.timer.model.state = island_core::timer::State::Running { deadline: 0 };
                    SendMessageW(hwnd, WM_POWERBROADCAST, 18, 0);
                    assert!(TIMER_PENDING.get());
                });
                SendMessageW(hwnd, WM_NULL, 0, 0);
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert_eq!(app.timer.model.state, island_core::timer::State::Finished);
                    assert_eq!(app.timer.model.completed, 1);
                    assert!(app.timer.armed.is_none());
                });
                SendMessageW(hwnd, WM_TIMER, timer_view::WAKE, 0);
                APP.with(|cell| {
                    assert_eq!(cell.borrow().as_ref().unwrap().timer.model.completed, 1)
                });
                assert!(!TIMER_PENDING.get());

                // The previous handler swallowed this message: GetFocus remained NULL.
                SendMessageW(hwnd, WM_ACTIVATE, WA_ACTIVE as usize, 0);
                assert_eq!(
                    GetFocus(),
                    hwnd,
                    "activation must run default focus handling"
                );
                // Reproduce a key delivered by a nested Win32 callback while rendering
                // owns APP. It must survive until the outer callback can process it.
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    app.transition.set(false, 0.0, false);
                    app.transition.set(true, app.time(), true);
                    app.navigation.focus = Some(island_ui::navigation::Action::ToggleMedia);
                    SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                });
                SendMessageW(hwnd, WM_TIMER, FRAME, 0);
                APP.with(|cell| {
                    assert!(
                        !cell.borrow().as_ref().unwrap().transition.expanded,
                        "Escape during a native callback must not be lost"
                    );
                    cell.borrow_mut()
                        .as_mut()
                        .unwrap()
                        .transition
                        .set(true, 0.0, false);
                });
                SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert!(!app.transition.expanded, "focused Escape must collapse");
                    assert!(app.navigation.focus.is_none());
                    assert!(app.mouse.is_null());
                    assert!(app.error.is_none());
                });
                SetFocus(null_mut());
                APP.with(|cell| {
                    cell.borrow_mut()
                        .as_mut()
                        .unwrap()
                        .transition
                        .set(true, 0.0, false)
                });
                SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                APP.with(|cell| assert!(cell.borrow().as_ref().unwrap().transition.expanded));
                SendMessageW(hwnd, WM_LBUTTONUP, 0, 0);
                APP.with(|cell| assert!(!cell.borrow().as_ref().unwrap().transition.expanded));
                // A stale recovery timer must not create a tray icon or reserve work area.
                SendMessageW(hwnd, WM_TIMER, SHELL_RECOVERY, 0);
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert_eq!(app.shell_attempts, 0);
                    assert!(app.mode_error.is_none());
                });
                // Model an explicit drag without injecting input or activating any user window.
                SetFocus(hwnd);
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    let original = app.settings.clone();
                    app.moving = Some(Moving {
                        gesture: Drag {
                            start: [10, 10],
                            anchor: [300, 8],
                            moved: true,
                        },
                        original,
                    });
                    app.settings.position = Placement {
                        x: 900000,
                        y: 900000,
                    };
                });
                SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert!(app.moving.is_none());
                    assert_eq!(app.settings.position, Placement::default());
                    assert!(app.suppress_release);
                });
                SendMessageW(hwnd, WM_LBUTTONUP, 0, 0);
                APP.with(|cell| assert!(!cell.borrow().as_ref().unwrap().transition.expanded));
                APP.with(|cell| {
                    let mut state = cell.borrow_mut();
                    let app = state.as_mut().unwrap();
                    app.moving = Some(Moving {
                        gesture: Drag {
                            start: [10, 10],
                            anchor: [300, 8],
                            moved: true,
                        },
                        original: app.settings.clone(),
                    });
                    app.settings.position = Placement {
                        x: 900000,
                        y: 900000,
                    };
                    SendMessageW(hwnd, WM_CAPTURECHANGED, 0, 0); // Reentrant capture loss must survive.
                });
                apply_capture_lost();
                APP.with(|cell| {
                    let state = cell.borrow();
                    let app = state.as_ref().unwrap();
                    assert!(app.moving.is_none());
                    assert_eq!(app.settings.position, Placement::default());
                });
            });
            APP.with(|cell| drop(cell.borrow_mut().take()));
            DestroyWindow(hwnd);
            UnregisterClassW(class, instance);
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
        }
    }
}
