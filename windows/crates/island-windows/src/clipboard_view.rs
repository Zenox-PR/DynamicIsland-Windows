//! Opt-in clipboard history: event driven, memory only, erased when the module is off.
use super::*;
use clipboard::Capture;
use island_core::clipboard::{History, Refusal};
use island_ui::navigation::{Action, ITEM_ROWS};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
};

pub(super) const CHANGED: u32 = WM_APP + 11;
pub(super) const EXPIRY: usize = 7;

fn now() -> u64 {
    timer_view::now()
}

#[derive(Default)]
pub(super) struct View {
    pub history: History,
    worker: Option<worker::Worker<u64, (u64, Capture)>>,
    pub listening: bool,
    generation: u64,
    pub offset: usize,
    pub notice: &'static str,
}

impl App {
    /// Matches the system listener to the consent. Turning it off erases everything.
    pub(super) fn clipboard_apply(&mut self) {
        let wanted = self.settings.modules.clipboard_enabled;
        if wanted == self.clipboard.listening {
            return;
        }
        if wanted {
            // SAFETY: our HWND; the listener is removed on disable and in Drop.
            self.clipboard.listening = unsafe { AddClipboardFormatListener(self.hwnd) } != 0;
            self.clipboard.notice = if self.clipboard.listening {
                ""
            } else {
                "Surveillance indisponible."
            };
        } else {
            self.clipboard_stop();
        }
    }
    pub(super) fn clipboard_shutdown(&mut self) {
        self.clipboard_stop();
        self.clipboard.worker = None;
    }
    pub(super) fn clipboard_stop(&mut self) {
        if self.clipboard.listening {
            // SAFETY: removes only our own registration.
            unsafe {
                RemoveClipboardFormatListener(self.hwnd);
                KillTimer(self.hwnd, EXPIRY);
            }
            self.clipboard.listening = false;
        }
        self.clipboard.generation += 1; // a read already running is discarded
        self.clipboard.history.clear();
        self.clipboard.offset = 0;
        self.clipboard.notice = "";
    }
    /// WM_CLIPBOARDUPDATE: the read itself happens off the UI thread, because the source
    /// application may render its data lazily.
    pub(super) fn clipboard_update(&mut self) {
        // SAFETY: handle comparison only. Our own recopy is already in the history.
        if !self.clipboard.listening || unsafe { GetClipboardOwner() } == self.hwnd {
            return;
        }
        if self.clipboard.worker.is_none() {
            match worker::Worker::new(
                "island-clipboard",
                self.hwnd as isize,
                CHANGED,
                |generation| (generation, clipboard::read()),
            ) {
                Ok(worker) => self.clipboard.worker = Some(worker),
                Err(error) => {
                    diagnostic(&format!("clipboard worker unavailable: {error}"));
                    return;
                }
            }
        }
        if let Some(worker) = &self.clipboard.worker {
            worker.submit(self.clipboard.generation);
        }
    }
    pub(super) fn clipboard_changed(&mut self) -> io::Result<()> {
        while let Some((generation, capture)) =
            self.clipboard.worker.as_ref().and_then(|w| w.take())
        {
            self.clipboard_captured(generation, capture)?;
        }
        Ok(())
    }
    pub(super) fn clipboard_captured(
        &mut self,
        generation: u64,
        capture: Capture,
    ) -> io::Result<()> {
        if generation != self.clipboard.generation || !self.settings.modules.clipboard_enabled {
            return Ok(());
        }
        self.clipboard.notice = match capture {
            Capture::Text(text) => match self.clipboard.history.add(text, now()) {
                Ok(()) => {
                    self.clipboard.offset = 0;
                    ""
                }
                Err(Refusal::Sensitive) => "Contenu sensible ignoré.",
                Err(Refusal::TooLong) => "Texte trop long, ignoré.",
                Err(Refusal::Empty) => "",
            },
            Capture::Excluded => "Contenu protégé ignoré.",
            Capture::TooLong => "Texte trop long, ignoré.",
            Capture::Busy => "Presse-papiers occupé.",
            Capture::NotText => "",
        };
        self.clipboard_schedule();
        self.clipboard_redraw()
    }
    fn clipboard_redraw(&mut self) -> io::Result<()> {
        if self.settings.modules.clipboard_visible() && self.panel_ready() {
            self.navigation.pressed = None; // the row under a press may have changed
            self.render_key = None;
            self.frame()?;
        }
        Ok(())
    }
    /// One wake at the next expiry, so that old text really leaves memory.
    fn clipboard_schedule(&mut self) {
        // SAFETY: private timer on our HWND, replaced or released.
        unsafe {
            match self.clipboard.history.next_expiry() {
                Some(at) => {
                    let delay = at.saturating_sub(now()).clamp(10, 0x7fff_ffff) as u32;
                    SetTimer(self.hwnd, EXPIRY, delay, None);
                }
                None => {
                    KillTimer(self.hwnd, EXPIRY);
                }
            }
        }
    }
    pub(super) fn clipboard_expire(&mut self) -> io::Result<()> {
        let changed = self.clipboard.history.prune(now());
        self.clipboard_clamp();
        self.clipboard_schedule();
        if changed {
            self.clipboard_redraw()?;
        }
        Ok(())
    }
    /// Keeps the shown page inside a list that may have shrunk.
    fn clipboard_clamp(&mut self) {
        let rows = usize::from(ITEM_ROWS);
        let last = self.clipboard.history.items().len().saturating_sub(1) / rows * rows;
        self.clipboard.offset = self.clipboard.offset.min(last);
    }
    fn clipboard_row(&self, row: u8) -> Option<u32> {
        self.clipboard
            .history
            .items()
            .get(self.clipboard.offset + usize::from(row))
            .map(|item| item.id)
    }
    pub(super) fn clipboard_action(&mut self, action: Action) -> io::Result<()> {
        if !self.settings.modules.clipboard_visible() || self.privacy_locked() {
            return Ok(());
        }
        self.privacy_touch();
        self.clipboard.history.prune(now());
        match action {
            Action::ClipboardClear => {
                self.clipboard.history.clear();
                self.clipboard.notice = "Historique vidé.";
            }
            Action::ClipboardRemove(row) => {
                if let Some(id) = self.clipboard_row(row) {
                    self.clipboard.history.remove(id);
                }
            }
            Action::ClipboardCopy(row) => {
                if let Some(text) = self
                    .clipboard_row(row)
                    .and_then(|id| self.clipboard.history.get(id))
                    .map(|item| item.text.clone())
                {
                    self.clipboard.notice = match clipboard::write(self.hwnd, &text) {
                        Ok(()) => "Copié ! Collez avec Ctrl+V.",
                        Err(error) => {
                            diagnostic(&format!("clipboard write failed: {error}"));
                            "Copie impossible, réessayez."
                        }
                    };
                }
            }
            Action::PreviousItems => {
                self.clipboard.offset =
                    self.clipboard.offset.saturating_sub(usize::from(ITEM_ROWS));
            }
            Action::NextItems
                if self.clipboard.offset + usize::from(ITEM_ROWS)
                    < self.clipboard.history.items().len() =>
            {
                self.clipboard.offset += usize::from(ITEM_ROWS);
            }
            _ => {}
        }
        self.clipboard_clamp();
        self.clipboard_schedule();
        self.render_key = None;
        self.frame()
    }
    /// The explicit consent required before the history is ever turned on.
    pub(super) fn clipboard_consent(&mut self) -> bool {
        if cfg!(test) {
            return false; // tests never show a dialog, and refusal is the safe answer
        }
        // SAFETY: modal confirmation with constant strings; "No" is the default button.
        // The settings window, when open, waits behind the question.
        unsafe {
            MessageBoxW(
                settings_window::window(),
                w!(
                    "Activer l'historique du presse-papiers ?\n\nLes textes que vous copierez seront gardés en mémoire pendant 30 minutes au plus (12 éléments). Rien n'est écrit sur le disque ni envoyé sur Internet. Tout est effacé quand vous désactivez le module ou quittez.\n\nLes contenus marqués comme protégés et les secrets reconnaissables sont ignorés, mais cette détection ne peut pas être parfaite : un mot de passe ordinaire peut être conservé."
                ),
                w!("Dynamic Island — presse-papiers"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
            ) == IDYES
        }
    }
}
