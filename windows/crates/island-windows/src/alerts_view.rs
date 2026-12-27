//! Compact banner for internal alerts. One timer per displayed alert, no polling.
use super::*;
use island_core::{
    Transition,
    appearance::Motion,
    modules::Page,
    notify::{Alert, Center, Kind, power_alert},
    system::{Power, Selection},
};

pub(super) const ALERT: usize = 8;
/// The padlock of the unlock banner opens once the island has widened.
pub(super) const PADLOCK: usize = 12;
const PADLOCK_MS: u32 = 550;
/// The compact island widens to this; its height and top edge never change.
pub(super) const BANNER_WIDTH: f64 = 300.0;

#[derive(Default)]
pub(super) struct View {
    pub center: Center,
    pub banner: Transition,
    armed: Option<u64>,
    /// Previous power reading: alerts need a transition, never a single state.
    power: Option<Power>,
    /// The unlock banner still shows its closed padlock.
    pub locked: bool,
}

impl App {
    fn alerts_presentable(&self) -> bool {
        self.settings.appearance.alerts
            && !self.hidden
            && !self.transition.expanded
            && !self.transition.active()
            && self.moving.is_none()
    }

    /// Queues an alert; the next frame decides whether it can be shown.
    pub(super) fn alerts_push(&mut self, kind: Kind, title: &str, detail: String) {
        if !self.settings.appearance.alerts {
            return; // silent mode
        }
        self.alerts.center.push(
            Alert {
                kind,
                title: title.into(),
                detail,
            },
            timer_view::now(),
        );
        self.render_key = None;
    }

    /// Called from every frame: advances the queue, the banner motion and the single timer.
    pub(super) fn alerts_sync(&mut self) {
        let presentable = self.alerts_presentable();
        if self.alerts.center.poll(timer_view::now(), presentable) {
            self.render_key = None;
        }
        let show = presentable && self.alerts.center.current().is_some();
        let time = self.time();
        if !presentable {
            // Hiding or expanding starts from the plain compact shape at once.
            self.alerts.banner.set(false, time, false);
        } else if show != self.alerts.banner.expanded {
            self.alerts.banner.fast = self.settings.appearance.motion == Motion::Fast;
            let animate =
                self.settings.appearance.motion != Motion::Off && media_view::animations_allowed();
            self.alerts.banner.set(show, time, animate);
            // SAFETY: private frame timer on our HWND, stopped once both motions settle.
            if animate && unsafe { SetTimer(self.hwnd, FRAME, 15, None) } == 0 {
                self.alerts.banner.set(show, time, false);
            }
        }
        let deadline = self.alerts.center.deadline();
        if deadline != self.alerts.armed {
            // SAFETY: private ID bound to our HWND; a late message only re-polls.
            unsafe {
                KillTimer(self.hwnd, ALERT);
                self.alerts.armed = None;
                if let Some(end) = deadline {
                    let delay = end.saturating_sub(timer_view::now()).clamp(10, 60_000) as u32;
                    if SetTimer(self.hwnd, ALERT, delay, None) != 0 {
                        self.alerts.armed = deadline;
                    }
                }
            }
        }
    }

    pub(super) fn alerts_tick(&mut self) -> io::Result<()> {
        // SAFETY: our timer; alerts_sync arms the next one if needed.
        unsafe {
            KillTimer(self.hwnd, ALERT);
        }
        self.alerts.armed = None;
        self.render_key = None;
        self.frame()
    }

    pub(super) fn alerts_stop(&mut self) {
        // SAFETY: only our own timer.
        unsafe {
            KillTimer(self.hwnd, ALERT);
        }
        self.alerts.armed = None;
        self.alerts.center.clear();
    }

    /// Reads the battery once. Driven by Windows power events, never by a timer.
    pub(super) fn alerts_power(&mut self) -> io::Result<()> {
        let sample = system_info::sample(Selection {
            battery: true,
            ..Default::default()
        });
        let Some(battery) = sample.battery else {
            return Ok(());
        };
        let current = Power {
            battery,
            ac_online: sample.ac_online,
        };
        let previous = self.alerts.power.replace(current);
        if let Some(alert) = power_alert(previous, current) {
            self.alerts_push(alert.kind, &alert.title, alert.detail);
            self.frame()?;
        }
        Ok(())
    }

    /// Windows just unlocked the session, by whatever means it was set up with.
    pub(super) fn alerts_unlocked(&mut self) -> io::Result<()> {
        self.alerts_push(Kind::Unlocked, "Déverrouillé", String::new());
        if !self.settings.appearance.alerts || self.hwnd.is_null() {
            return Ok(());
        }
        self.alerts.locked = true;
        // SAFETY: private one-shot timer on our HWND.
        unsafe {
            SetTimer(self.hwnd, PADLOCK, PADLOCK_MS, None);
        }
        self.frame()
    }

    pub(super) fn padlock_tick(&mut self) -> io::Result<()> {
        // SAFETY: only our own timer.
        unsafe {
            KillTimer(self.hwnd, PADLOCK);
        }
        self.alerts.locked = false;
        self.render_key = None;
        self.frame()
    }

    /// A click on the banner opens the page it talks about.
    pub(super) fn alerts_click(&mut self) {
        let Some(kind) = self.alerts.center.current().map(|alert| alert.kind) else {
            return;
        };
        match kind {
            Kind::TimerDone => {
                self.settings.modules.navigate(Page::Timer);
            }
            Kind::FileAdded => {
                self.settings.modules.navigate(Page::Files);
            }
            Kind::BatteryLow | Kind::PowerConnected | Kind::PowerDisconnected => {
                self.settings.modules.navigate(Page::System);
            }
            Kind::Unlocked => {}
        }
        self.alerts.center.dismiss();
        let time = self.time();
        self.alerts.banner.set(false, time, false);
        self.render_key = None;
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_respects_silent_mode_hiding_and_the_open_panel() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Null window: no frame is presented; only the queue and banner state are checked.
        let mut app = App::for_window(null_mut());
        app.settings.appearance.motion = Motion::Off;
        app.settings.appearance.alerts = false;
        app.alerts_push(Kind::TimerDone, "Terminé", String::new());
        app.alerts_sync();
        assert!(app.alerts.center.current().is_none() && !app.alerts.banner.expanded);

        app.settings.appearance.alerts = true;
        app.hidden = true;
        app.alerts_push(Kind::TimerDone, "Terminé", "Travail".into());
        app.alerts_sync();
        assert!(!app.alerts.banner.expanded, "nothing shows while hidden");
        app.hidden = false;
        app.alerts_sync();
        assert!(app.alerts.banner.expanded, "an important alert waited");
        assert!(app.alerts.armed.is_some());
        app.transition.set(true, 0.0, false);
        app.alerts_sync();
        assert!(!app.alerts.banner.expanded && app.alerts.armed.is_none());
        app.transition.set(false, 0.0, false);
        app.alerts_sync();
        app.alerts_click();
        assert_eq!(app.settings.modules.page, Page::Timer);
        assert!(app.alerts.center.current().is_none() && !app.alerts.banner.expanded);
        app.alerts_stop();
    }
}
