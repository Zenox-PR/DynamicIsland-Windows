//! Applies what the settings window asked for. The window itself never touches App.
use super::*;
use island_core::{
    appearance::Motion,
    modules::{CATALOG, ModuleId},
};
use settings_window::{Request, Values};

impl App {
    /// Accent, motion and silent mode; the size is read directly by the next frame.
    pub(super) fn apply_appearance(&mut self) {
        let look = self.settings.appearance;
        island_ui::theme::set_accent(look.accent.color());
        self.transition.fast = look.motion == Motion::Fast;
        if !look.alerts {
            self.alerts_stop();
        }
        self.render_key = None;
    }

    pub(super) fn settings_values(&self) -> Values {
        let mut modules = [false; 6];
        for (on, module) in modules.iter_mut().zip(CATALOG) {
            *on = self.settings.modules.enabled(module.id);
        }
        Values {
            appearance: self.settings.appearance,
            modules,
            timer: self.settings.timer,
            shortcut: self.settings.shortcut.clone(),
            autostart: settings_window::autostart_allowed()
                .then(settings_window::autostart_enabled),
        }
    }

    pub(super) fn settings_open(&mut self) -> io::Result<()> {
        self.set_expanded(false)?;
        self.release_keyboard_focus(false);
        settings_window::open(self.hwnd, &self.settings_values())
    }

    pub(super) fn settings_request(&mut self) -> io::Result<()> {
        while let Some(request) = settings_window::take() {
            match request {
                Request::Save(values) => self.settings_save(values)?,
                Request::ClearHistory => {
                    self.clipboard.history.clear();
                    self.clipboard.offset = 0;
                    self.clipboard.notice = "Historique vidé.";
                    self.settings_refresh()?;
                    settings_window::status("Historique du presse-papiers vidé.");
                }
                Request::Recenter => {
                    self.show_compact(true)?;
                    settings_window::status("Encoche recentrée.");
                }
                Request::Reset => {
                    self.settings_reset()?;
                    settings_window::sync(&self.settings_values());
                    settings_window::status("Réglages réinitialisés.");
                }
                Request::FaceSetup => settings_window::status(if open_sign_in_options() {
                    "Choisissez « Reconnaissance faciale » dans la fenêtre Windows."
                } else {
                    "Ouvrez Paramètres Windows > Comptes > Options de connexion."
                }),
                Request::Refresh => settings_window::sync(&self.settings_values()),
            }
        }
        Ok(())
    }

    /// Replaces the global shortcut; false when it cannot be registered.
    fn bind_hotkey(&mut self, shortcut: &str) -> bool {
        // SAFETY: releases only a registration owned by this window.
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.hwnd, HOTKEY_ID);
            }
        }
        let (bound, ok) = match preferences::hotkey(shortcut) {
            // SAFETY: registration bound to our window, released on change and on drop.
            Ok(Some((modifiers, key))) => {
                let done = unsafe { RegisterHotKey(self.hwnd, HOTKEY_ID, modifiers, key) } != 0;
                (done, done)
            }
            Ok(None) => (false, true),
            Err(_) => (false, false),
        };
        self.hotkey = bound;
        ok
    }

    fn settings_refresh(&mut self) -> io::Result<()> {
        self.close_popover(false);
        self.navigation = Default::default();
        self.persist();
        self.stop_media_timer();
        self.render_key = None;
        self.frame()
    }

    fn settings_save(&mut self, values: Values) -> io::Result<()> {
        let old = self.settings.shortcut.clone();
        if values.shortcut != old {
            if !self.bind_hotkey(&values.shortcut) {
                self.bind_hotkey(&old);
                settings_window::sync(&self.settings_values());
                settings_window::status(
                    "Raccourci déjà pris par une autre application. Rien n'a été modifié.",
                );
                return Ok(());
            }
            self.settings.shortcut = values.shortcut.clone();
        }
        let mut note = None;
        // Turning the protection off needs Windows Hello first; turning it on does not.
        let unprotect = self.settings.appearance.protect && !values.appearance.protect;
        let protect = !self.settings.appearance.protect && values.appearance.protect;
        let cover = !self.settings.appearance.lock_cover && values.appearance.lock_cover;
        if self.settings.appearance.lock_cover && !values.appearance.lock_cover {
            note = Some("Votre image reste ; Windows y affiche son petit lecteur.");
        }
        self.settings.appearance = values.appearance;
        self.settings.appearance.protect |= unprotect;
        if cover {
            if lock_cover::allowed() && lock_cover::managed() {
                self.settings.appearance.lock_cover = false;
                note = Some("Choisissez « Image » dans Paramètres > Écran de verrouillage.");
            } else {
                note = Some(
                    "Pendant la musique, la pochette remplace votre image, puis elle revient.",
                );
            }
        }
        self.apply_appearance();
        if protect {
            self.privacy_lock()?;
        }
        for (on, module) in values.modules.into_iter().zip(CATALOG) {
            self.set_module(module.id, on)?;
            if module.id == ModuleId::Clipboard && on && !self.settings.modules.clipboard_enabled {
                note = Some("Presse-papiers laissé désactivé.");
            }
        }
        if values.timer != self.settings.timer {
            if self
                .timer
                .model
                .configure(values.timer, self.timer.model.mode)
            {
                self.settings.timer = values.timer;
            } else {
                note = Some("Durées inchangées : un minuteur est en cours.");
            }
        }
        if let Some(wanted) = values.autostart
            && settings_window::autostart_allowed()
            && wanted != settings_window::autostart_enabled()
            && let Err(error) = settings_window::set_autostart(wanted)
        {
            diagnostic(&format!("startup entry unchanged: {error}"));
            note = Some("Démarrage avec Windows inchangé : écriture refusée.");
        }
        self.settings_refresh()?;
        self.lock_sync()?;
        settings_window::sync(&self.settings_values());
        if unprotect {
            // The window owns the Windows dialog and shows the outcome; until then the
            // switch stays on, because the protection is still in force.
            settings_window::status("Confirmez avec Windows Hello pour retirer la protection.");
            let owner = settings_window::window();
            self.privacy_request(privacy_view::Purpose::Disable, owner);
            return Ok(());
        }
        settings_window::status(note.unwrap_or(""));
        Ok(())
    }

    /// Back to the defaults. Shortcut and file lists, and the startup entry, stay as they are.
    fn settings_reset(&mut self) -> io::Result<()> {
        let mut defaults = preferences::Settings::default();
        self.bind_hotkey(&defaults.shortcut);
        for module in CATALOG {
            self.set_module(module.id, defaults.modules.enabled(module.id))?;
        }
        if !self
            .timer
            .model
            .configure(defaults.timer, defaults.timer_mode)
        {
            defaults.timer = self.settings.timer;
            defaults.timer_mode = self.settings.timer_mode;
        }
        self.settings = defaults;
        self.apply_appearance();
        self.privacy_lock()?;
        self.settings_refresh()?;
        self.lock_sync()
    }
}

/// Windows' sign-in options, where it says itself whether the camera can recognise a face.
/// Never opened by the tests.
fn open_sign_in_options() -> bool {
    if cfg!(test) {
        return true;
    }
    // SAFETY: constant NUL-terminated strings; a documented address of Windows Settings.
    let opened = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            w!("ms-settings:signinoptions"),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    opened as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::appearance::Accent;

    #[test]
    fn saved_values_apply_without_consent_registry_or_hotkeys() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Null window: nothing is presented, no global registration is requested.
        let mut app = App::for_window(null_mut());
        app.hidden = true;
        let mut values = app.settings_values();
        assert_eq!(
            values.autostart, None,
            "tests never offer the startup entry"
        );
        values.appearance.zoom = 130;
        values.appearance.accent = Accent::Mint;
        values.appearance.motion = Motion::Fast;
        values.modules = [true, true, true, false, true, false];
        values.timer.work = 40;
        app.settings_save(values).unwrap();
        assert_eq!(app.settings.appearance.zoom, 130);
        assert!(app.transition.fast);
        assert_eq!(island_ui::theme::accent(), Accent::Mint.color());
        assert!(!app.settings.modules.system_enabled && !app.settings.modules.files_enabled);
        assert!(
            !app.settings.modules.clipboard_enabled && !app.clipboard.listening,
            "a refused consent keeps the clipboard off"
        );
        assert_eq!(app.settings.timer.work, 40);
        // Unticking the protection changes nothing until Windows Hello has answered.
        let mut values = app.settings_values();
        values.appearance.protect = false;
        app.settings_save(values).unwrap();
        assert!(app.settings.appearance.protect && app.privacy_pending());
        app.settings_reset().unwrap();
        let mut reset = app.settings.clone();
        reset.monitor.clear(); // the frame records the primary screen again
        assert_eq!(reset, preferences::Settings::default());
        assert_eq!(island_ui::theme::accent(), Accent::Ice.color());
    }
}
