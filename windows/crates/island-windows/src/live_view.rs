//! What the resting compact island shows, and opening it by hovering. Both are driven by
//! events and one-shot timers: nothing polls and nothing animates for decoration.
use super::*;
use island_core::{
    media::{Artwork, Playback},
    modules::Page,
    timer::{State, clock},
};
use std::sync::Arc;
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

pub(super) const LIVE: usize = 9;
pub(super) const HOVER: usize = 10;
const OPEN_DELAY: u32 = 300;
/// Longer than the opening delay: leaving by accident must not close the panel at once.
const LEAVE_DELAY: u32 = 450;

#[derive(Debug)]
pub(super) enum Live {
    Media {
        title: String,
        art: Option<Arc<Artwork>>,
    },
    Timer {
        label: &'static str,
        time: String,
    },
    Clock(String),
}
impl PartialEq for Live {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Media { title, art }, Self::Media { title: t, art: a }) => {
                title == t && art.as_ref().map(Arc::as_ptr) == a.as_ref().map(Arc::as_ptr)
            }
            (Self::Timer { label, time }, Self::Timer { label: l, time: t }) => {
                label == l && time == t
            }
            (Self::Clock(a), Self::Clock(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    pub shown: Option<Live>,
    /// The open panel came from hovering: leaving it closes it again.
    opened: bool,
    /// The press that pins a hover-opened panel must not also collapse it.
    pinning: bool,
    armed: bool,
    /// Just collapsed under the pointer: wait for it to leave before opening again.
    blocked: bool,
}

/// "14:32" and "dim. 27 déc." from calendar fields; weekday 0 is Sunday, month 1 is January.
pub(super) fn date_parts(now: &SYSTEMTIME) -> (String, String) {
    const DAYS: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    (
        format!("{:02}:{:02}", now.wHour, now.wMinute),
        format!(
            "{} {} {}",
            DAYS[usize::from(now.wDayOfWeek) % 7],
            now.wDay,
            MONTHS[usize::from(now.wMonth.clamp(1, 12)) - 1]
        ),
    )
}

/// Current text and the delay until the next minute.
fn wall_clock() -> (String, u32) {
    // SAFETY: the structure is filled by value from a parameterless query.
    let now = unsafe {
        let mut now = std::mem::zeroed();
        GetLocalTime(&mut now);
        now
    };
    let elapsed = u32::from(now.wSecond) * 1000 + u32::from(now.wMilliseconds);
    let (time, date) = date_parts(&now);
    (
        format!("{time}  ·  {date}"),
        60_000_u32.saturating_sub(elapsed) + 50,
    )
}

impl App {
    /// A running or paused countdown first, then what is playing, then the time.
    fn live_content(&self) -> Option<Live> {
        if !self.settings.appearance.compact_info {
            return None;
        }
        if self.settings.modules.timer_enabled {
            let model = &self.timer.model;
            let label = match model.state {
                State::Running { .. } => Some(model.phase.label()),
                State::Paused { .. } => Some("En pause"),
                State::Ready | State::Finished => None,
            };
            if let Some(label) = label {
                return Some(Live::Timer {
                    label,
                    time: clock(model.remaining(timer_view::now())),
                });
            }
        }
        if self.settings.modules.media_enabled
            && let Some(session) = self.media_view.snapshot.active()
            && session.playback == Playback::Playing
        {
            let title = [&session.title, &session.source_name]
                .into_iter()
                .find(|text| !text.is_empty())
                .map_or_else(|| "Lecture en cours".into(), Clone::clone);
            return Some(Live::Media {
                title,
                art: session.artwork.clone(),
            });
        }
        Some(Live::Clock(wall_clock().0))
    }

    /// Called from every frame: refreshes the content and arms the next useful wake.
    pub(super) fn live_sync(&mut self) {
        let shows = !self.hidden;
        let content = shows.then(|| self.live_content()).flatten();
        if content != self.live.shown {
            self.live.shown = content;
            self.render_key = None;
        }
        if self.hwnd.is_null() {
            return;
        }
        let resting = shows
            && !self.transition.expanded
            && !self.transition.active()
            && !self.alerts.banner.expanded;
        let delay = match &self.live.shown {
            _ if !resting => None,
            Some(Live::Timer { .. }) if matches!(self.timer.model.state, State::Running { .. }) => {
                Some((self.timer.model.remaining(timer_view::now()) % 1000) as u32 + 15)
            }
            Some(Live::Clock(_)) => Some(wall_clock().1),
            _ => None,
        };
        // SAFETY: private timer on our HWND; setting it again only replaces the delay.
        unsafe {
            match delay {
                Some(delay) => {
                    SetTimer(self.hwnd, LIVE, delay, None);
                }
                None => {
                    KillTimer(self.hwnd, LIVE);
                }
            }
        }
    }

    /// Opening from the compact island shows the page of what it was displaying.
    pub(super) fn live_open(&mut self) {
        if self.transition.expanded {
            return;
        }
        let page = match self.live.shown {
            Some(Live::Media { .. }) => Page::Media,
            Some(Live::Timer { .. }) => Page::Timer,
            _ => return,
        };
        let before = self.settings.modules;
        if self.settings.modules.navigate(page) && self.settings.modules != before {
            self.render_key = None;
            self.persist();
        }
    }

    fn hover_allowed(&self) -> bool {
        // SAFETY: key state queries only. A held button means a drag or a selection.
        let busy = unsafe {
            [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_CONTROL]
                .into_iter()
                .any(|key| GetAsyncKeyState(i32::from(key)) < 0)
        };
        self.settings.appearance.hover_open
            && !busy
            && !self.hidden
            && self.moving.is_none()
            && !self.move_armed
            && !self.alerts.banner.expanded
    }

    /// No slack around the shape: WM_MOUSELEAVE fires at its edge, and a margin would
    /// turn a pointer resting just outside into a repeating wake.
    fn pointer_inside(&self) -> bool {
        let mut point = POINT::default();
        // SAFETY: writes one local point.
        unsafe { GetCursorPos(&mut point) != 0 && self.contains(point) }
    }

    /// Inside the rounded shape as it is on screen.
    pub(super) fn contains(&self, point: POINT) -> bool {
        distance(
            f64::from(point.x - self.bounds.left),
            f64::from(point.y - self.bounds.top),
            f64::from(self.bounds.right - self.bounds.left),
            f64::from(self.bounds.bottom - self.bounds.top),
            self.radius,
        ) <= 0.0
    }

    pub(super) fn hover_arm(&mut self, delay: u32) {
        // SAFETY: private one-shot timer on our HWND.
        self.live.armed = unsafe { SetTimer(self.hwnd, HOVER, delay, None) } != 0;
    }

    pub(super) fn hover_disarm(&mut self) {
        if self.live.armed {
            // SAFETY: only our own timer.
            unsafe {
                KillTimer(self.hwnd, HOVER);
            }
            self.live.armed = false;
        }
    }

    fn track_leave(&self) {
        let mut event = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: asks for one WM_MOUSELEAVE on our own window.
        unsafe {
            TrackMouseEvent(&mut event);
        }
    }

    pub(super) fn hover_move(&mut self) {
        if self.transition.expanded {
            if self.live.opened {
                self.hover_disarm();
                self.track_leave();
            }
        } else if self.live.blocked {
            self.track_leave();
        } else if !self.live.armed && self.hover_allowed() {
            self.hover_arm(OPEN_DELAY);
            self.track_leave();
        }
    }

    pub(super) fn hover_leave(&mut self) {
        // A closing panel that now passes clicks is followed by raw input instead.
        if !self.transition.expanded && self.through.passing {
            return;
        }
        self.live.blocked = false;
        if self.transition.expanded && self.live.opened {
            self.hover_arm(LEAVE_DELAY);
        } else {
            self.hover_disarm();
        }
    }

    pub(super) fn hover_tick(&mut self) -> io::Result<()> {
        self.hover_disarm();
        if !self.transition.expanded {
            // Passing clicks, only a pointer that rested opens, whatever the hover setting.
            let open = if self.passes_clicks() {
                self.through.dwell.fire() && self.pointer_inside() && self.rest_allowed()
            } else {
                self.pointer_inside() && self.hover_allowed()
            };
            if open {
                // No focus request: hovering never takes the keyboard from another app.
                self.live_open();
                if self.alerts.banner.expanded {
                    self.alerts_click();
                }
                self.set_expanded(true)?;
                self.live.opened = true;
                self.track_leave();
            }
        } else if self.live.opened && self.popover.is_none() && self.moving.is_none() {
            if self.pointer_inside() {
                self.track_leave();
            } else {
                self.set_expanded(false)?;
            }
        }
        Ok(())
    }

    /// A press keeps a hover-opened panel open until an explicit close.
    pub(super) fn hover_press(&mut self) {
        self.hover_disarm();
        self.live.pinning = std::mem::take(&mut self.live.opened) && self.transition.expanded;
    }

    pub(super) fn hover_release(&mut self) -> bool {
        std::mem::take(&mut self.live.pinning)
    }

    /// Every collapse, whatever its cause, forgets the hover session.
    pub(super) fn hover_collapsed(&mut self) {
        self.hover_disarm();
        self.live.opened = false;
        let mut point = POINT::default();
        // SAFETY: writes one local point.
        if unsafe { GetCursorPos(&mut point) } != 0 {
            // The compact island keeps the top edge and horizontal centre of the panel.
            let centre = (self.bounds.left + self.bounds.right) / 2;
            let half = (86.0 * self.scale) as i32;
            self.live.blocked = (centre - half..centre + half).contains(&point.x)
                && (self.bounds.top..self.bounds.top + (32.0 * self.scale) as i32)
                    .contains(&point.y);
        }
        self.through.dwell.collapsed(self.live.blocked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::media::Snapshot;

    #[test]
    fn calendar_text_is_french_and_zero_padded() {
        let at = |hour, minute, weekday, day, month| {
            date_parts(&SYSTEMTIME {
                wHour: hour,
                wMinute: minute,
                wDayOfWeek: weekday,
                wDay: day,
                wMonth: month,
                ..Default::default()
            })
        };
        assert_eq!(at(9, 5, 0, 27, 12), ("09:05".into(), "dim. 27 déc.".into()));
        assert_eq!(at(23, 59, 6, 1, 1), ("23:59".into(), "sam. 1 janv.".into()));
    }

    #[test]
    fn compact_prefers_the_countdown_and_opens_what_it_shows() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Null window: content and navigation only, no timer and no frame.
        let mut app = App::for_window(null_mut());
        app.settings.modules.page = Page::Home;
        app.live_sync();
        assert!(matches!(app.live.shown, Some(Live::Clock(_))));
        app.live_open();
        assert_eq!(
            app.settings.modules.page,
            Page::Home,
            "the clock has no page"
        );

        app.media_view.snapshot = Snapshot::default();
        app.timer.model.primary(timer_view::now());
        app.live_sync();
        assert!(matches!(
            &app.live.shown,
            Some(Live::Timer { label: "Minuteur", time }) if time.ends_with(":00") || time.starts_with("24")
        ));
        app.live_open();
        assert_eq!(app.settings.modules.page, Page::Timer);
        app.timer.model.primary(timer_view::now());
        app.live_sync();
        assert!(matches!(
            app.live.shown,
            Some(Live::Timer {
                label: "En pause",
                ..
            })
        ));

        app.settings.appearance.compact_info = false;
        app.live_sync();
        assert!(app.live.shown.is_none());
        app.settings.appearance.compact_info = true;
        app.hidden = true;
        app.live_sync();
        assert!(app.live.shown.is_none(), "nothing is prepared while hidden");
    }

    #[test]
    fn a_press_pins_a_hover_opened_panel_once() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let mut app = App::for_window(null_mut());
        app.transition.set(true, 0.0, false);
        app.live.opened = true;
        app.hover_press();
        assert!(app.hover_release(), "that click only keeps the panel open");
        app.hover_press();
        assert!(!app.hover_release(), "the next click behaves as usual");
    }
}
