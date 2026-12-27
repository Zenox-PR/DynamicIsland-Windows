//! Full-screen player shown while the user is away and music plays. Our own window: the
//! Windows lock screen belongs to the secure desktop, where only its picture can be
//! changed (see `lock_cover`).
use super::*;
use island_core::media::{Artwork, Playback, Session};
use std::sync::Arc;
use windows_sys::Win32::System::{
    Power::{CallNtPowerInformation, SystemExecutionState},
    SystemInformation::{GetLocalTime, GetTickCount},
};

pub(super) const AMBIENT: usize = 11;
pub(super) const CLOSE: u32 = WM_APP + 15;
const IDLE_MS: u32 = 60_000;
/// Music is there but something else holds the screen: look again later.
const RETRY_MS: u32 = 15_000;
/// Only while the screen is up: any input must dismiss it quickly.
const WATCH_MS: u32 = 200;
/// The menu click that opened it must not close it.
const GRACE_MS: u32 = 700;
const CLASS: windows_sys::core::PCWSTR = w!("DynamicIsland.Ambient");

#[derive(Clone, Debug)]
pub(super) struct Content {
    pub title: String,
    pub artist: String,
    pub art: Option<Arc<Artwork>>,
    pub time: String,
    pub date: String,
}
impl Content {
    fn key(&self) -> (&str, &str, usize, &str, &str) {
        (
            &self.title,
            &self.artist,
            self.art.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize),
            &self.time,
            &self.date,
        )
    }
}

pub(super) struct View {
    pub window: HWND,
    surface: Option<Surface>,
    drawn: Option<Content>,
    origin: POINT,
    opened: u32,
    input: u32,
    /// Asked for from the menu: stays even if the music is paused.
    manual: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            window: null_mut(),
            surface: None,
            drawn: None,
            origin: POINT::default(),
            opened: 0,
            input: 0,
            manual: false,
        }
    }
}

fn last_input() -> u32 {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: writes one local structure.
    unsafe {
        GetLastInputInfo(&mut info);
    }
    info.dwTime
}

/// A video player or a presentation asks Windows to keep the screen on: never cover it.
fn display_required() -> bool {
    let mut state = 0u32;
    // SAFETY: a query with a four-byte output and no input.
    let status = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            std::ptr::null(),
            0,
            (&mut state as *mut u32).cast(),
            4,
        )
    };
    status == 0 && state & 2 != 0 // ES_DISPLAY_REQUIRED
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: our class on the UI thread; dismissal is only posted to the main window.
    unsafe {
        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_KEYDOWN | WM_SYSKEYDOWN
            | WM_CLOSE => {
                PostMessageW(WINDOW.load(Ordering::Relaxed) as HWND, CLOSE, 0, 0);
                0
            }
            WM_SETCURSOR => {
                SetCursor(null_mut());
                1
            }
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl App {
    fn ambient_session(&self, manual: bool) -> Option<&Session> {
        if !self.settings.modules.media_enabled {
            return None;
        }
        self.media_view
            .snapshot
            .active()
            .filter(|s| manual || s.playback == Playback::Playing)
    }

    /// May the screen take over by itself? Music only, and nothing else holding the screen.
    fn ambient_wanted(&self) -> bool {
        self.settings.appearance.ambient
            && !self.visibility.manual
            && self
                .ambient_session(false)
                .is_some_and(|s| s.kind.as_deref() != Some("Vidéo"))
    }

    fn ambient_content(&self) -> Option<Content> {
        let session = self.ambient_session(self.ambient.manual)?;
        // SAFETY: filled by value from a parameterless query.
        let now = unsafe {
            let mut now = std::mem::zeroed();
            GetLocalTime(&mut now);
            now
        };
        let (time, date) = live_view::date_parts(&now);
        Some(Content {
            title: if session.title.is_empty() {
                "Lecture en cours".into()
            } else {
                session.title.clone()
            },
            artist: if session.artist.is_empty() {
                session.source_name.clone()
            } else {
                session.artist.clone()
            },
            art: session.artwork.clone(),
            time,
            date,
        })
    }

    fn ambient_timer(&self, delay: Option<u32>) {
        // SAFETY: private timer on our HWND; setting it again replaces the delay.
        unsafe {
            match delay {
                Some(delay) => {
                    SetTimer(self.hwnd, AMBIENT, delay, None);
                }
                None => {
                    KillTimer(self.hwnd, AMBIENT);
                }
            }
        }
    }

    /// Follows media events: opens when due, refreshes or leaves when open.
    pub(super) fn ambient_sync(&mut self) -> io::Result<()> {
        if self.hwnd.is_null() {
            return Ok(());
        }
        if !self.ambient.window.is_null() {
            if self.visibility.manual || self.ambient_content().is_none() {
                self.ambient_close();
            } else {
                self.ambient_draw()?;
                self.ambient_timer(Some(WATCH_MS));
            }
            return Ok(());
        }
        if !self.ambient_wanted() {
            self.ambient_timer(None);
            return Ok(());
        }
        // SAFETY: parameterless tick counter, same clock as the last input time.
        let idle = unsafe { GetTickCount() }.wrapping_sub(last_input());
        if idle < IDLE_MS {
            self.ambient_timer(Some((IDLE_MS - idle).max(1000)));
        } else if self.visibility.fullscreen || display_required() {
            self.ambient_timer(Some(RETRY_MS));
        } else {
            self.ambient_open(false)?;
        }
        Ok(())
    }

    pub(super) fn ambient_tick(&mut self) -> io::Result<()> {
        if !self.ambient.window.is_null() {
            let input = last_input();
            let mut point = POINT::default();
            // SAFETY: local output; tick counter read.
            let (moved, young) = unsafe {
                GetCursorPos(&mut point);
                (
                    (point.x - self.ambient.origin.x).abs() > 8
                        || (point.y - self.ambient.origin.y).abs() > 8,
                    GetTickCount().wrapping_sub(self.ambient.opened) < GRACE_MS,
                )
            };
            if young {
                self.ambient.input = input;
                self.ambient.origin = point;
            } else if input != self.ambient.input || moved {
                self.ambient_close();
            }
        }
        self.ambient_sync()
    }

    pub(super) fn ambient_open(&mut self, manual: bool) -> io::Result<()> {
        if !self.ambient.window.is_null() || self.ambient_session(manual).is_none() {
            return Ok(());
        }
        // SAFETY: class and window are owned by this thread; the monitor query is local.
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return Ok(());
            }
            let instance = GetModuleHandleW(null_mut());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class); // already registered after the first opening
            let area = info.rcMonitor;
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("Dynamic Island — lecture en cours"),
                WS_POPUP,
                area.left,
                area.top,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return Err(io::Error::last_os_error());
            }
            self.ambient.window = window;
            self.ambient.surface = Some(Surface::new(width, height)?);
            self.ambient.drawn = None;
            self.ambient.manual = manual;
            self.ambient.opened = GetTickCount();
            self.ambient.input = last_input();
            GetCursorPos(&mut self.ambient.origin);
        }
        self.ambient_draw()?;
        // SAFETY: our new window. The keyboard is only taken if Windows allows it, so
        // that the key which dismisses the screen does not reach a hidden application.
        unsafe {
            ShowWindow(self.ambient.window, SW_SHOWNOACTIVATE);
            SetForegroundWindow(self.ambient.window);
        }
        self.ambient_timer(Some(WATCH_MS));
        Ok(())
    }

    fn ambient_draw(&mut self) -> io::Result<()> {
        let Some(content) = self.ambient_content() else {
            return Ok(());
        };
        if self
            .ambient
            .drawn
            .as_ref()
            .is_some_and(|drawn| drawn.key() == content.key())
        {
            return Ok(());
        }
        let mut bounds = RECT::default();
        // SAFETY: our window.
        unsafe {
            GetWindowRect(self.ambient.window, &mut bounds);
        }
        if let Some(surface) = &mut self.ambient.surface {
            surface.draw_ambient(&content, false)?;
            surface.present(self.ambient.window, bounds.left, bounds.top)?;
        }
        self.ambient.drawn = Some(content);
        Ok(())
    }

    /// Frees the window and its full-screen bitmap.
    pub(super) fn ambient_close(&mut self) {
        let window = std::mem::replace(&mut self.ambient.window, null_mut());
        if window.is_null() {
            return;
        }
        self.ambient.surface = None;
        self.ambient.drawn = None;
        self.ambient.manual = false;
        // SAFETY: destroys our own window, whose procedure never borrows App.
        unsafe {
            DestroyWindow(window);
        }
        self.ambient_timer(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::media::Snapshot;

    #[test]
    fn only_playing_music_may_take_the_screen() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let mut app = App::for_window(null_mut());
        assert!(!app.ambient_wanted(), "nothing plays");
        let mut session = Session {
            id: 1,
            playback: Playback::Playing,
            kind: Some("Musique".into()),
            ..Default::default()
        };
        let play = |app: &mut App, session: &Session| {
            app.media_view.snapshot = Snapshot {
                sessions: vec![session.clone()],
                selected: Some(1),
                ..Default::default()
            };
        };
        play(&mut app, &session);
        assert!(app.ambient_wanted());
        app.settings.appearance.ambient = false;
        assert!(!app.ambient_wanted());
        app.settings.appearance.ambient = true;
        app.visibility.manual = true;
        assert!(!app.ambient_wanted(), "island hidden on purpose");
        app.visibility.manual = false;
        session.kind = Some("Vidéo".into());
        play(&mut app, &session);
        assert!(!app.ambient_wanted());
        session.kind = None;
        session.playback = Playback::Paused;
        play(&mut app, &session);
        assert!(!app.ambient_wanted());
        assert!(app.ambient_session(true).is_some(), "the menu may show it");
    }
}
