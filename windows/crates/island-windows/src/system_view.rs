//! System page coordinator: collects only while the page is on screen and stable.
//! One UI timer paces one dormant worker; every visibility or selection change invalidates
//! the previous generation, so a late result can neither redraw, reopen nor focus anything.
use super::*;
use island_core::system::{Monitor, Panel, Sample, Selection, demand};

pub(super) const WAKE: usize = 6;
const FIRST_INTERVAL: u32 = 1000; // second CPU/network reference, without a long blank row
const INTERVAL: u32 = 2000;

#[derive(Default)]
pub(super) struct View {
    pub monitor: Monitor,
    pub worker: Option<system_worker::Worker>,
    pub active: Option<Selection>,
    generation: u64,
    in_flight: bool,
    battery_due: bool,
    interval: u32,
}

impl App {
    pub(super) fn panel(&self) -> Panel {
        Panel {
            hidden: self.hidden,
            expanded: self.transition.expanded,
            animating: self.transition.active(),
        }
    }

    /// Idempotent: called from every frame, acts only when the demand changes.
    pub(super) fn system_sync(&mut self) {
        let wanted = demand(
            &self.settings.modules,
            self.settings.indicators,
            self.panel(),
        );
        if wanted == self.system.active {
            return;
        }
        self.system_stop_timer();
        self.system.generation += 1;
        self.system.in_flight = false;
        self.system.monitor.reset(); // never average over an invisible period
        self.system.active = wanted;
        self.system.battery_due = true;
        if let Some(selection) = wanted {
            self.system_request();
            if selection.periodic() {
                self.system_arm(FIRST_INTERVAL);
            }
        }
    }

    fn system_arm(&mut self, interval: u32) {
        // SAFETY: private ID on our HWND; SetTimer replaces the previous period.
        if unsafe { SetTimer(self.hwnd, WAKE, interval, None) } != 0 {
            self.system.interval = interval;
        } else {
            diagnostic("system refresh timer unavailable");
        }
    }

    pub(super) fn system_stop_timer(&mut self) {
        if self.system.interval != 0 {
            // SAFETY: only our timer; a queued message rechecks the demand.
            unsafe {
                KillTimer(self.hwnd, WAKE);
            }
            self.system.interval = 0;
        }
    }

    fn system_request(&mut self) {
        let Some(mut selection) = self.system.active else {
            return;
        };
        if self.system.in_flight {
            return;
        }
        selection.battery &= self.system.battery_due;
        if !selection.any() {
            return;
        }
        if self.system.worker.is_none() {
            match system_worker::Worker::new(self.hwnd as isize) {
                Ok(worker) => self.system.worker = Some(worker),
                Err(error) => {
                    // Not fatal: the rows stay in their unmeasured state.
                    diagnostic(&format!("system worker unavailable: {error}"));
                    return;
                }
            }
        }
        if let Some(worker) = &self.system.worker {
            worker.request(self.system.generation, selection);
            self.system.in_flight = true;
            if selection.battery {
                self.system.battery_due = false;
            }
        }
    }

    pub(super) fn system_tick(&mut self) {
        self.system_sync();
        let Some(selection) = self.system.active else {
            self.system_stop_timer(); // a message queued before the panel closed
            return;
        };
        self.system_request();
        if selection.periodic() && self.system.interval != INTERVAL {
            self.system_arm(INTERVAL);
        }
    }

    pub(super) fn system_changed(&mut self) -> io::Result<()> {
        if let Some((generation, sample)) = self.system.worker.as_ref().and_then(|w| w.take()) {
            self.system_apply(generation, &sample)?;
        }
        Ok(())
    }

    fn system_apply(&mut self, generation: u64, sample: &Sample) -> io::Result<()> {
        if generation != self.system.generation || self.system.active.is_none() {
            return Ok(()); // late result of a closed page or a previous selection
        }
        self.system.in_flight = false;
        let before = self.system.monitor.readings;
        self.system.monitor.apply(sample);
        // Only for a selected battery: otherwise the flag never clears and passes would chain.
        if self.system.battery_due && self.battery_selected() {
            self.system_request(); // a power event arrived during the previous pass
        }
        if self.system.monitor.readings != before && self.panel().ready() {
            self.render_key = None;
            self.frame()?;
        }
        Ok(())
    }

    /// Windows power events: battery is event driven, and a resume restarts the references.
    pub(super) fn system_power(&mut self, resumed: bool) {
        if self.system.active.is_none() {
            return; // a hidden page reads the battery again when it opens
        }
        if resumed {
            self.system.generation += 1;
            self.system.in_flight = false;
            self.system.monitor.reset();
        } else if !self.battery_selected() {
            return; // nothing selected depends on this event; keep the cadence
        }
        self.system.battery_due = true;
        self.system_request();
    }

    fn battery_selected(&self) -> bool {
        self.system.active.is_some_and(|s| s.battery)
    }

    pub(super) fn system_menu(&mut self) -> io::Result<()> {
        let shown = self.settings.indicators.0;
        let items = [
            (1, w!("Processeur"), shown.cpu),
            (2, w!("Mémoire"), shown.memory),
            (3, w!("Batterie"), shown.battery),
            (4, w!("Réseau (cartes physiques)"), shown.network),
        ];
        // SAFETY: owned synchronous popup menu with fixed commands, destroyed on every path.
        let choice = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Err(io::Error::last_os_error());
            }
            for (id, text, checked) in items {
                let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
                if AppendMenuW(menu, flags, id, text) == 0 {
                    let error = io::Error::last_os_error();
                    DestroyMenu(menu);
                    return Err(error);
                }
            }
            let point = POINT {
                x: self.bounds.left + (262.0 * self.scale) as i32,
                y: self.bounds.top + (163.0 * self.scale) as i32,
            };
            let _skin = crate::dark_menu::apply(menu);
            let choice = TrackPopupMenu(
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
            choice
        };
        self.toggle_indicator(choice as usize)
    }

    fn toggle_indicator(&mut self, choice: usize) -> io::Result<()> {
        let shown = &mut self.settings.indicators.0;
        match choice {
            1 => shown.cpu = !shown.cpu,
            2 => shown.memory = !shown.memory,
            3 => shown.battery = !shown.battery,
            4 => shown.network = !shown.network,
            _ => return Ok(()),
        }
        self.persist();
        self.render_key = None;
        self.frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::{
        modules::Page,
        system::{Indicators, Memory, Reading},
    };

    fn answer(app: &App) -> Sample {
        Sample {
            requested: app.system.active.unwrap(),
            memory: Memory::new(100, 40),
            ..Default::default()
        }
    }

    #[test]
    fn collection_follows_real_visibility_and_discards_late_results() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // SAFETY: hidden owned window; no tray, foreground change or input injection.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Island.System.Test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null_mut()),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let outcome = std::panic::catch_unwind(|| {
                let mut app = App::for_window(hwnd);
                app.settings.modules.page = Page::System;
                app.system_sync();
                assert!(app.system.active.is_none() && app.system.worker.is_none());

                app.transition.set(true, 0.0, false);
                app.system_sync();
                let first = app.system.generation;
                assert_eq!(app.system.active, Some(Selection::ALL));
                assert_eq!(app.system.interval, FIRST_INTERVAL);
                assert!(app.system.worker.is_some() && app.system.in_flight);
                app.system_sync();
                assert_eq!(app.system.generation, first, "stable state requests once");

                // Unstable, hidden, other page, disabled or nothing selected.
                let changes: [fn(&mut App); 5] = [
                    |a| a.transition.set(false, a.time(), false),
                    |a| a.hidden = true,
                    |a| a.settings.modules.page = Page::Home,
                    |a| a.settings.modules.system_enabled = false,
                    |a| a.settings.indicators = Indicators(Selection::default()),
                ];
                for (index, change) in changes.into_iter().enumerate() {
                    let stale = app.system.generation;
                    let sample = answer(&app);
                    change(&mut app);
                    app.system_sync();
                    assert!(app.system.active.is_none(), "case {index}");
                    assert_eq!(app.system.interval, 0, "case {index}");
                    assert_eq!(KillTimer(hwnd, WAKE), 0, "case {index}: timer released");
                    app.system_apply(stale, &sample).unwrap();
                    assert_eq!(app.system.monitor.readings.memory, Reading::Pending);
                    app.system_tick(); // queued WM_TIMER and power event must not rearm
                    app.system_power(false);
                    assert!(app.system.active.is_none() && !app.system.in_flight);
                    app.hidden = false;
                    app.settings.modules.page = Page::System;
                    app.settings.modules.system_enabled = true;
                    app.settings.indicators = Indicators::default();
                    app.transition.set(true, 0.0, false);
                    app.system_sync();
                    assert_eq!(app.system.interval, FIRST_INTERVAL);
                }

                // A current result is applied without expanding or focusing anything.
                app.hidden = true;
                app.system_sync();
                app.hidden = false;
                app.system_sync();
                let stale = app.system.generation - 1;
                app.system_apply(stale, &answer(&app)).unwrap();
                assert_eq!(app.system.monitor.readings.memory, Reading::Pending);
                assert!(app.system.in_flight);

                // Battery alone: one reading, then events only, never a periodic wake.
                app.settings.indicators = Indicators(Selection {
                    battery: true,
                    ..Default::default()
                });
                app.system_sync();
                assert_eq!(app.system.interval, 0);
                assert!(app.system.in_flight && !app.system.battery_due);
                app.system_power(false);
                assert!(
                    app.system.battery_due,
                    "coalesced behind the pass in flight"
                );

                // Without the battery, a finished pass or a power event must start nothing.
                for only in [
                    Selection {
                        cpu: true,
                        ..Default::default()
                    },
                    Selection {
                        memory: true,
                        ..Default::default()
                    },
                    Selection {
                        network: true,
                        ..Default::default()
                    },
                ] {
                    app.settings.indicators = Indicators(only);
                    app.system_sync();
                    assert!(app.system.in_flight);
                    let sample = answer(&app);
                    app.hidden = true; // apply without presenting a frame
                    app.system_apply(app.system.generation, &sample).unwrap();
                    app.hidden = false;
                    assert!(!app.system.in_flight, "{only:?} restarted by itself");
                    app.system_power(false);
                    assert!(!app.system.in_flight, "{only:?} restarted on power");
                }

                // Not navigation_action: this plain window cannot present a layered frame.
                app.settings.modules.navigate(Page::Home);
                app.system_sync();
                assert!(app.system.active.is_none());
                drop(app); // joins the worker
                assert_eq!(KillTimer(hwnd, WAKE), 0);
            });
            DestroyWindow(hwnd);
            if let Err(e) = outcome {
                std::panic::resume_unwind(e);
            }
        }
    }
}
