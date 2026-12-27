//! Windows Hello in front of the clipboard and files pages. Windows asks for the PIN (or
//! whatever Hello method is set up) in its own dialog: nothing typed there reaches us.
use super::*;
use island_core::lock::Lock;
use windows::{
    Security::Credentials::UI::{UserConsentVerificationResult as Result_, UserConsentVerifier},
    Win32::{
        Foundation::HWND as Owner,
        System::WinRT::{
            IUserConsentVerifierInterop, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::HSTRING,
};
use windows_future::IAsyncOperation;

pub(super) const ANSWERED: u32 = WM_APP + 16;
pub(super) const EXPIRY: usize = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Show the protected pages.
    Open,
    /// Remove the protection from the settings window.
    Disable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Verified,
    /// Cancelled, wrong code, busy or failed: nothing changes.
    Refused,
    /// Windows says that Hello cannot be used by this account.
    Unavailable,
}
impl Answer {
    fn code(self) -> isize {
        match self {
            Self::Verified => 1,
            Self::Refused => 2,
            Self::Unavailable => 3,
        }
    }
    /// Anything unknown is a refusal.
    pub(super) fn from_code(code: isize) -> Self {
        match code {
            1 => Self::Verified,
            3 => Self::Unavailable,
            _ => Self::Refused,
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    pub lock: Lock,
    /// The one dialog being answered; an older generation is ignored.
    pending: Option<(usize, Purpose)>,
    generation: usize,
    pub notice: &'static str,
    /// Windows reported no usable Hello: the page says where to set it up.
    pub missing: bool,
}

fn classify(result: Result_) -> Answer {
    match result {
        Result_::Verified => Answer::Verified,
        Result_::DeviceNotPresent | Result_::NotConfiguredForUser | Result_::DisabledByPolicy => {
            Answer::Unavailable
        }
        _ => Answer::Refused,
    }
}

/// Blocks until the Windows dialog is closed: only for its own thread.
fn verify(owner: isize, message: &str) -> windows::core::Result<Result_> {
    let interop = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    // SAFETY: the handle is only the parent of the dialog; a destroyed one is refused.
    let operation: IAsyncOperation<Result_> = unsafe {
        interop.RequestVerificationForWindowAsync(Owner(owner as _), &HSTRING::from(message))?
    };
    operation.join()
}

impl App {
    fn private_page(&self) -> bool {
        self.settings.modules.clipboard_visible() || self.settings.modules.files_visible()
    }

    /// Whether the content of the visible page must stay hidden.
    pub(super) fn privacy_locked(&self) -> bool {
        self.settings.appearance.protect
            && self.private_page()
            && !self.privacy.lock.is_open(timer_view::now())
    }

    pub(super) fn privacy_pending(&self) -> bool {
        self.privacy.pending.is_some()
    }

    /// Opens the Windows Hello dialog, unless one is already waiting. Only after a click
    /// or a command: hovering or starting the program never asks for anything.
    pub(super) fn privacy_request(&mut self, purpose: Purpose, owner: HWND) {
        if self.privacy.pending.is_some() {
            return;
        }
        self.privacy.generation += 1;
        let generation = self.privacy.generation;
        self.privacy.pending = Some((generation, purpose));
        self.privacy.notice = "";
        if cfg!(test) {
            return; // tests answer themselves and never show a dialog
        }
        let message = match purpose {
            Purpose::Open => "Afficher vos textes copiés et vos fichiers",
            Purpose::Disable => "Retirer la protection du presse-papiers et des fichiers",
        };
        let (owner, island) = (owner as isize, self.hwnd as isize);
        let spawned = std::thread::Builder::new()
            .name("island-hello".into())
            .spawn(move || {
                // SAFETY: balanced on this short-lived thread.
                let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                let answer = match verify(owner, message) {
                    Ok(result) => classify(result),
                    Err(error) => {
                        diagnostic(&format!("Windows Hello failed: {error}"));
                        Answer::Refused
                    }
                };
                if initialized {
                    // SAFETY: paired with the initialization above.
                    unsafe { RoUninitialize() }
                }
                // SAFETY: payload-free numbers; harmless if the window is gone.
                unsafe {
                    PostMessageW(island as _, ANSWERED, generation, answer.code());
                }
            });
        if spawned.is_err() {
            self.privacy.pending = None;
            self.privacy.notice = "Windows Hello indisponible.";
        }
    }

    pub(super) fn privacy_answered(&mut self, generation: usize, answer: Answer) -> io::Result<()> {
        let Some((expected, purpose)) = self.privacy.pending else {
            return Ok(());
        };
        if expected != generation {
            return Ok(());
        }
        self.privacy.pending = None;
        self.privacy.missing = answer == Answer::Unavailable;
        match (purpose, answer) {
            (Purpose::Open, Answer::Verified) => {
                self.privacy.lock.open(timer_view::now());
                self.privacy.notice = "";
                self.privacy_schedule();
                // The dialog may have taken the click that closes the panel.
                if self.private_page() && !self.transition.expanded && !self.hidden {
                    self.set_expanded(true)?;
                }
            }
            (Purpose::Open, Answer::Refused) => {
                self.privacy.notice = "Vérification annulée.";
            }
            (Purpose::Open, Answer::Unavailable) => {
                self.privacy.notice = "Aucun code PIN Windows Hello.";
            }
            // Without Hello there is nothing to verify, and keeping the protection would
            // lock the pages for good.
            (Purpose::Disable, Answer::Verified | Answer::Unavailable) => {
                self.settings.appearance.protect = false;
                self.persist();
                settings_window::sync(&self.settings_values());
                settings_window::status("Protection retirée.");
            }
            (Purpose::Disable, Answer::Refused) => {
                settings_window::sync(&self.settings_values());
                settings_window::status("Protection conservée.");
            }
        }
        self.privacy_redraw()
    }

    /// Locks at once: session locked, sleep, or protection turned back on.
    pub(super) fn privacy_lock(&mut self) -> io::Result<()> {
        self.privacy.lock.close();
        self.privacy.pending = None;
        self.privacy.notice = "";
        self.privacy_schedule();
        self.privacy_redraw()
    }

    /// An action on a protected page restarts the delay.
    pub(super) fn privacy_touch(&mut self) {
        self.privacy.lock.touch(timer_view::now());
        self.privacy_schedule();
    }

    /// One wake at the closing time, so that the content really leaves the screen.
    fn privacy_schedule(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        // SAFETY: private timer on our HWND, replaced or released.
        unsafe {
            match self.privacy.lock.remaining(timer_view::now()) {
                Some(delay) => {
                    SetTimer(self.hwnd, EXPIRY, delay.clamp(10, 0x7fff_ffff) as u32, None);
                }
                None => {
                    KillTimer(self.hwnd, EXPIRY);
                }
            }
        }
    }

    pub(super) fn privacy_expire(&mut self) -> io::Result<()> {
        if self.privacy.lock.is_open(timer_view::now()) {
            self.privacy_schedule();
            return Ok(());
        }
        self.privacy_lock()
    }

    fn privacy_redraw(&mut self) -> io::Result<()> {
        if self.private_page() && self.panel_ready() {
            self.navigation.pressed = None;
            self.navigation.focus = self
                .navigation
                .focus
                .filter(|a| island_ui::navigation::tab_name(*a).is_some());
            self.render_key = None;
            self.frame()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::modules::Page;
    use island_ui::navigation::Action;

    fn app() -> App {
        // Hidden and without a window: state changes only, no frame and no dialog.
        let mut app = App::for_window(null_mut());
        app.hidden = true;
        app.settings.modules.page = Page::Files;
        app
    }

    #[test]
    fn content_stays_hidden_until_verified_and_locks_again() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let mut app = app();
        assert!(app.privacy_locked(), "protected by default");
        assert_eq!(app.list_rows(), 0);
        let content = app.list_content().unwrap();
        assert!(content.locked);
        assert_eq!(content.labels.len(), 1);
        assert_eq!(content.labels[0].0, Action::Unlock);

        for answer in [Answer::Refused, Answer::Unavailable] {
            app.privacy_request(Purpose::Open, null_mut());
            let (generation, _) = app.privacy.pending.unwrap();
            app.privacy_answered(generation, answer).unwrap();
            assert!(app.privacy_locked() && !app.privacy.notice.is_empty());
            let text = app.list_content().unwrap().empty.unwrap();
            assert_eq!(text.contains("Paramètres"), answer == Answer::Unavailable);
        }

        app.privacy_request(Purpose::Open, null_mut());
        let (generation, _) = app.privacy.pending.unwrap();
        // A second request is ignored, and so is an answer to an older one.
        app.privacy_request(Purpose::Disable, null_mut());
        assert_eq!(app.privacy.pending, Some((generation, Purpose::Open)));
        app.privacy_answered(generation - 1, Answer::Verified)
            .unwrap();
        assert!(app.privacy_locked());
        app.privacy_answered(generation, Answer::Verified).unwrap();
        assert!(!app.privacy_locked());
        assert!(!app.list_content().unwrap().locked);
        app.privacy_lock().unwrap();
        assert!(app.privacy_locked());
    }

    #[test]
    fn an_answer_arriving_after_a_session_lock_opens_nothing() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let mut app = app();
        app.privacy_request(Purpose::Open, null_mut());
        let (generation, _) = app.privacy.pending.unwrap();
        app.privacy_lock().unwrap();
        app.privacy_answered(generation, Answer::Verified).unwrap();
        assert!(app.privacy_locked());
    }

    #[test]
    fn protection_is_removed_only_by_hello_or_when_hello_does_not_exist() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        for (answer, kept) in [
            (Answer::Refused, true),
            (Answer::Verified, false),
            (Answer::Unavailable, false),
        ] {
            let mut app = app();
            app.privacy_request(Purpose::Disable, null_mut());
            let (generation, _) = app.privacy.pending.unwrap();
            app.privacy_answered(generation, answer).unwrap();
            assert_eq!(app.settings.appearance.protect, kept, "{answer:?}");
        }
    }

    #[test]
    fn only_explicit_windows_codes_count() {
        assert_eq!(classify(Result_::Verified), Answer::Verified);
        for result in [
            Result_::Canceled,
            Result_::RetriesExhausted,
            Result_::DeviceBusy,
        ] {
            assert_eq!(classify(result), Answer::Refused);
        }
        assert_eq!(classify(Result_(99)), Answer::Refused);
        assert_eq!(classify(Result_::NotConfiguredForUser), Answer::Unavailable);
        for answer in [Answer::Verified, Answer::Refused, Answer::Unavailable] {
            assert_eq!(Answer::from_code(answer.code()), answer);
        }
        assert_eq!(Answer::from_code(0), Answer::Refused);
    }
}
