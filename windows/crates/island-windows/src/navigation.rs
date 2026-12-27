//! Panel navigation and module lifecycle coordination. Visibility policy remains in App.
use super::*;
use island_core::modules::{ModuleId, Page};
use island_ui::{
    media::Action as MediaAction,
    navigation::{self as layout, Action, ITEM_ROWS},
};
use std::time::Duration;

/// One wheel notch.
const NOTCH: i32 = 120;
/// Shortest time between two tab changes, so a touchpad flick cannot cross the bar.
const PAUSE: Duration = Duration::from_millis(120);

/// Wheel travel not yet turned into a tab change.
#[derive(Default)]
pub(super) struct Wheel {
    travel: i32,
    stepped: Option<Instant>,
}

/// Text of a list page, in the same layout as its controls.
pub(super) struct ListContent {
    pub header: String,
    pub empty: Option<&'static str>,
    /// Nothing private is in this content; it is centred around the unlock button.
    pub locked: bool,
    pub labels: Vec<(Action, String, bool)>,
}

impl App {
    pub(super) fn media_page(&self) -> bool {
        self.settings.modules.media_visible()
    }
    pub(super) fn panel_ready(&self) -> bool {
        self.panel().ready()
    }
    /// Total entries and first shown entry of the visible list page.
    fn list_position(&self) -> Option<(usize, usize)> {
        if self.settings.modules.clipboard_visible() {
            Some((self.clipboard.history.items().len(), self.clipboard.offset))
        } else if self.settings.modules.files_visible() {
            Some((self.shelf.shelf.entries.len(), self.shelf.offset))
        } else {
            None
        }
    }
    pub(super) fn list_rows(&self) -> u8 {
        if self.privacy_locked() {
            return 0;
        }
        self.list_position().map_or(0, |(count, offset)| {
            count.saturating_sub(offset).min(usize::from(ITEM_ROWS)) as u8
        })
    }
    /// More entries than rows: the page arrows exist only then.
    pub(super) fn list_paged(&self) -> bool {
        !self.privacy_locked()
            && self
                .list_position()
                .is_some_and(|(count, _)| count > usize::from(ITEM_ROWS))
    }
    /// An empty list row has no control, neither for the pointer nor for the keyboard.
    fn control_exists(&self, action: Action) -> bool {
        layout::row_of(action).is_none_or(|row| row < self.list_rows())
            && (self.list_paged() || !matches!(action, Action::PreviousItems | Action::NextItems))
    }
    pub(super) fn list_content(&self) -> Option<ListContent> {
        let (count, offset) = self.list_position()?;
        if self.privacy_locked() {
            let header = if self.privacy.notice.is_empty() {
                "Protégé par Windows Hello"
            } else {
                self.privacy.notice
            };
            let hidden = if self.privacy.missing {
                "Créez un code PIN : Paramètres > Comptes > Connexion."
            } else if self.settings.modules.clipboard_visible() {
                "Vos textes copiés sont masqués."
            } else {
                "Vos fichiers sont masqués."
            };
            return Some(ListContent {
                header: header.into(),
                empty: Some(hidden),
                locked: true,
                labels: vec![(Action::Unlock, "Déverrouiller".into(), false)],
            });
        }
        let rows = usize::from(ITEM_ROWS);
        let mut labels = Vec::new();
        if count > rows {
            labels.push((Action::PreviousItems, "‹".into(), offset == 0));
            labels.push((Action::NextItems, "›".into(), offset + rows >= count));
        }
        let shown = 0..self.list_rows();
        let (header, empty) = if self.settings.modules.clipboard_visible() {
            labels.push((Action::ClipboardClear, "Vider".into(), count == 0));
            for row in shown {
                if let Some(item) = self
                    .clipboard
                    .history
                    .items()
                    .get(offset + usize::from(row))
                {
                    labels.push((Action::ClipboardCopy(row), item.preview(), false));
                    labels.push((Action::ClipboardRemove(row), "✕".into(), false));
                }
            }
            let header = if self.clipboard.notice.is_empty() {
                if count == 0 {
                    "Gardés 30 minutes au plus".into()
                } else {
                    "Cliquez un texte pour le recopier".into()
                }
            } else {
                self.clipboard.notice.into()
            };
            (header, "Copiez un texte (Ctrl+C) : il apparaîtra ici.")
        } else {
            labels.push((Action::FilesAdd, "+ Ajouter".into(), false));
            for row in shown {
                if let Some(entry) = self.shelf.shelf.entries.get(offset + usize::from(row)) {
                    let missing = self.shelf.missing.contains(&entry.id);
                    let name = if missing {
                        format!("{} (introuvable)", entry.name())
                    } else {
                        entry.name().into()
                    };
                    labels.push((Action::FilesOpen(row), name, missing));
                    labels.push((Action::FilesReveal(row), "Voir".into(), missing));
                    labels.push((Action::FilesRemove(row), "✕".into(), false));
                }
            }
            let header = if self.shelf.notice.is_empty() {
                "Cliquez pour ouvrir · originaux intacts".into()
            } else {
                self.shelf.notice.clone()
            };
            (
                header,
                "Déposez des fichiers ici, ou utilisez « + Ajouter ».",
            )
        };
        Some(ListContent {
            header,
            empty: (count == 0).then_some(empty),
            locked: false,
            labels,
        })
    }
    /// The single path that turns a module on or off, with its native resources.
    pub(super) fn set_module(&mut self, id: ModuleId, enabled: bool) -> io::Result<()> {
        if self.settings.modules.enabled(id) == enabled {
            return Ok(());
        }
        match id {
            ModuleId::Media => {
                // Allocate only on the first activation; later disables retain a
                // sleeping worker, with all native subscriptions removed on its MTA.
                if enabled && self.media_worker.is_none() {
                    self.media_worker = Some(media::Worker::new(self.hwnd as isize)?);
                }
                if let Some(worker) = &self.media_worker {
                    worker.set_enabled(enabled);
                }
                self.media_view = media_view::View::default();
            }
            ModuleId::Timer => {
                self.reconcile_timer();
                self.timer.model.pause(timer_view::now());
            }
            ModuleId::Launcher => {
                if let Some(worker) = &self.launcher.worker {
                    worker.set_enabled(enabled);
                }
                if !enabled {
                    launcher_editor::close();
                    self.launcher.editing = false;
                }
            }
            ModuleId::Clipboard => {
                if enabled && !self.clipboard_consent() {
                    return Ok(());
                }
            }
            ModuleId::System | ModuleId::Files => {}
        }
        self.settings.modules.set_enabled(id, enabled);
        match id {
            ModuleId::Media => self.lock_sync()?,
            ModuleId::Clipboard => self.clipboard_apply(),
            ModuleId::Files => self.shelf_apply(),
            _ => {}
        }
        Ok(())
    }
    fn toggle_module(&mut self, id: ModuleId) -> io::Result<()> {
        self.set_module(id, !self.settings.modules.enabled(id))
    }
    /// What the user clicked or typed on the panel. A tile or a tab turns its module on first
    /// (the clipboard still asks, and a refusal leaves the page where it was). Commands
    /// from elsewhere never enable anything.
    fn activate(&mut self, action: Action) -> io::Result<()> {
        let action = layout::open_of(action);
        if let Some(&(id, ..)) = layout::TILES.iter().find(|tile| tile.1 == action) {
            self.set_module(id, true)?;
        }
        self.navigation_action(action)?;
        if matches!(action, Action::OpenClipboard | Action::OpenFiles) {
            self.privacy_prompt();
        }
        Ok(())
    }
    /// Asks Windows Hello when the page just opened on purpose is protected.
    pub(super) fn privacy_prompt(&mut self) {
        if self.privacy_locked() {
            self.privacy_request(privacy_view::Purpose::Open, self.hwnd);
        }
    }
    pub(super) fn navigation_action(&mut self, action: Action) -> io::Result<()> {
        let before = self.settings.modules;
        let action = layout::open_of(action);
        match action {
            // Already turned into the command of its module.
            Action::Tab(_) => return Ok(()),
            Action::OpenLauncher => {
                self.open_launcher_page()?;
            }
            Action::ToggleMedia => self.toggle_module(ModuleId::Media)?,
            Action::ToggleTimer => self.toggle_module(ModuleId::Timer)?,
            Action::ToggleLauncher => self.toggle_module(ModuleId::Launcher)?,
            Action::ToggleSystem => self.toggle_module(ModuleId::System)?,
            Action::ToggleClipboard => self.toggle_module(ModuleId::Clipboard)?,
            Action::ToggleFiles => self.toggle_module(ModuleId::Files)?,
            Action::AddShortcut
            | Action::FavoriteFilter
            | Action::PreviousShortcuts
            | Action::NextShortcuts
            | Action::Launch(_)
            | Action::Pin(_)
            | Action::EditShortcut(_) => return self.launcher_action(action),
            Action::OpenSystem => {
                self.settings.modules.navigate(Page::System);
            }
            Action::SystemMeasures => return self.system_menu(),
            Action::OpenTimer => {
                self.settings.modules.navigate(Page::Timer);
            }
            Action::Countdown
            | Action::Pomodoro
            | Action::TimerPrimary
            | Action::TimerReset
            | Action::TimerSettings => {
                return self.timer_action(action);
            }
            Action::Home => {
                self.settings.modules.navigate(Page::Home);
            }
            Action::OpenMedia => {
                self.settings.modules.navigate(Page::Media);
            }
            Action::OpenClipboard => {
                self.settings.modules.navigate(Page::Clipboard);
            }
            Action::OpenFiles => self.open_files_page(),
            Action::ClipboardClear | Action::ClipboardCopy(_) | Action::ClipboardRemove(_) => {
                return self.clipboard_action(action);
            }
            Action::FilesAdd
            | Action::FilesOpen(_)
            | Action::FilesReveal(_)
            | Action::FilesRemove(_) => return self.shelf_action(action),
            Action::PreviousItems | Action::NextItems => {
                return if self.settings.modules.clipboard_visible() {
                    self.clipboard_action(action)
                } else {
                    self.shelf_action(action)
                };
            }
            Action::Preferences => return self.settings_open(),
            Action::Unlock => {
                self.privacy_prompt();
                return Ok(());
            }
        }
        if self.settings.modules != before {
            self.close_popover(false);
            self.media_view.focus = None;
            self.media_view.hover = None;
            self.media_view.pressed = None;
            self.navigation = layout::Feedback::default();
            self.persist();
            self.stop_media_timer();
            self.render_key = None;
            self.frame()?;
        }
        Ok(())
    }
    fn navigation_hit(&self, lp: LPARAM) -> Option<Action> {
        layout::hit(
            (lp as u16 as i16) as f64 / self.scale,
            ((lp >> 16) as u16 as i16) as f64 / self.scale,
            self.settings.modules,
            self.privacy_locked(),
        )
        .filter(|action| self.control_exists(*action))
    }
    pub(super) fn navigation_pointer(&mut self, lp: Option<LPARAM>, down: bool) -> bool {
        if !self.panel_ready() {
            return false;
        }
        let hit = lp.and_then(|p| self.navigation_hit(p));
        let changed = hit != self.navigation.hover || down;
        self.navigation.hover = hit;
        if down {
            self.navigation.pressed = hit;
            if hit.is_some() {
                self.navigation.focus = hit;
                self.media_view.focus = None;
                self.focus_for_explicit_open();
            } else {
                self.navigation.focus = None;
            }
        } else if lp.is_none() {
            self.navigation.pressed = None;
        }
        if changed {
            self.render_key = None;
            let result = self.frame();
            self.record(result);
        }
        if hit.is_some() {
            unsafe {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
            }
        }
        hit.is_some()
    }
    pub(super) fn navigation_click(&mut self, lp: LPARAM) -> bool {
        if !self.panel_ready() {
            return false;
        }
        let hit = self.navigation_hit(lp);
        let pressed = self.navigation.pressed.take();
        if let Some(action) = hit {
            if pressed == Some(action) {
                let result = self.activate(action);
                self.record(result);
            }
            self.render_key = None;
            let result = self.frame();
            self.record(result);
            return true;
        }
        false
    }
    pub(super) fn navigation_key(&mut self, key: u16) -> bool {
        if !self.panel_ready() {
            return false;
        }
        if key == VK_TAB {
            let mut order: Vec<(Option<Action>, Option<MediaAction>)> =
                layout::actions(self.settings.modules, self.privacy_locked())
                    .into_iter()
                    .filter(|a| self.control_exists(*a))
                    .map(|a| (Some(a), None))
                    .collect();
            if self.media_page() {
                order.extend(
                    island_ui::media::ACTIONS
                        .into_iter()
                        .map(|a| (None, Some(a))),
                );
            }
            let index = order
                .iter()
                .position(|v| *v == (self.navigation.focus, self.media_view.focus));
            let backwards = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
            let next = match index {
                None => {
                    if backwards {
                        order.len() - 1
                    } else {
                        0
                    }
                }
                Some(i) => {
                    if backwards {
                        (i + order.len() - 1) % order.len()
                    } else {
                        (i + 1) % order.len()
                    }
                }
            };
            (self.navigation.focus, self.media_view.focus) = order[next];
            self.render_key = None;
            let result = self.frame();
            self.record(result);
            return true;
        }
        if matches!(key, VK_RETURN | VK_SPACE)
            && let Some(action) = self.navigation.focus
            && self.control_exists(action)
        {
            let result = self.activate(action);
            self.record(result);
            // Changing page forgets the pointer state; the keyboard stays on its tab.
            if layout::tab_name(action).is_some() {
                self.navigation.focus = Some(action);
                self.render_key = None;
                let result = self.frame();
                self.record(result);
            }
            return true;
        }
        false
    }
    /// One notch moves one tab. Precision touchpads send many small deltas, so travel is
    /// added up. Nothing is turned on and Windows Hello is not asked by scrolling.
    pub(super) fn navigation_wheel(&mut self, delta: i16) {
        if !self.panel_ready() || self.popover.is_some() || self.moving.is_some() {
            return;
        }
        let delta = i32::from(delta);
        if self.wheel.travel.signum() != delta.signum() {
            self.wheel.travel = 0;
        }
        self.wheel.travel += delta;
        if self.wheel.travel.abs() < NOTCH {
            return;
        }
        let step = -self.wheel.travel.signum();
        self.wheel.travel = 0;
        if self.wheel.stepped.is_some_and(|at| at.elapsed() < PAUSE) {
            return;
        }
        if let Some(action) = layout::neighbour(self.settings.modules, step) {
            self.wheel.stepped = Some(Instant::now());
            let result = self.navigation_action(action);
            self.record(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::modules::ModuleId;

    #[test]
    fn only_a_clicked_tile_turns_a_module_on() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Hidden and without a window: page and module changes only, no frame.
        let mut app = App::for_window(null_mut());
        app.hidden = true;
        app.settings.modules.page = Page::Home;
        app.settings.modules.set_enabled(ModuleId::System, false);
        app.navigation_action(Action::OpenSystem).unwrap();
        assert!(!app.settings.modules.system_enabled);
        assert_eq!(app.settings.modules.page, Page::Home);
        app.activate(Action::OpenSystem).unwrap();
        assert!(app.settings.modules.system_enabled);
        assert_eq!(app.settings.modules.page, Page::System);
        // A tab of the bar is the same command as the tile.
        app.settings.modules.set_enabled(ModuleId::System, false);
        app.activate(Action::Tab(3)).unwrap();
        assert!(app.settings.modules.system_enabled);
        assert_eq!(app.settings.modules.page, Page::System);
    }
}
