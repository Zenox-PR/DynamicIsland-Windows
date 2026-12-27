//! File references page. Only paths are stored: nothing is copied, and removing a
//! reference never touches its original. All file system access runs on one worker.
use super::*;
use island_core::{
    launcher::local_path,
    modules::Page,
    notify::Kind,
    shelf::{MAX_FILE, Refusal, Shelf, opens_directly},
};
use island_ui::navigation::{Action, ITEM_ROWS};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
            FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
            FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::HSTRING,
};

pub(super) const CHANGED: u32 = WM_APP + 12;
pub(super) const PICK: u32 = WM_APP + 14;
/// One drop or dialog selection never adds more than this.
pub(super) const BATCH: usize = 32;

enum Job {
    Load(PathBuf),
    Save(PathBuf, Shelf),
    Add(Vec<String>),
    Check(Vec<(u32, String)>),
    Open(u32, String),
    Reveal(u32, String),
}
enum Event {
    Loaded(Result<Shelf, String>),
    Saved(Option<String>),
    Resolved { paths: Vec<String>, refused: usize },
    Checked(Vec<u32>),
    Gone(u32),
    Opened(Option<String>),
}

#[derive(Default)]
pub(super) struct View {
    pub shelf: Shelf,
    worker: Option<worker::Worker<Job, Event>>,
    loaded: bool,
    loading: bool,
    /// An unreadable list is preserved on disk: nothing is written over it.
    broken: bool,
    page_open: bool,
    pub offset: usize,
    pub missing: Vec<u32>,
    pub notice: String,
    /// Tests use their own file instead of the real list.
    pub path: Option<PathBuf>,
}

fn list_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("ISLAND_SHELF_PATH") {
        return Ok(path.into());
    }
    Ok(preferences::path()?.with_file_name("files.ini"))
}

fn load(path: &Path) -> Result<Shelf, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Shelf::default()),
        Err(e) => return Err(format!("Liste illisible : {e}")),
    };
    let mut text = String::new();
    file.take(MAX_FILE as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("Liste illisible : {e}"))?;
    Shelf::parse(&text).map_err(String::from)
}

fn save(path: &Path, shelf: &Shelf) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&temp)?;
    file.write_all(shelf.text().as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temp, path) // replaces the previous list atomically on NTFS
}

/// Canonical local path and whether it is a folder; None when absent or redirected away.
fn resolve(path: &str) -> Option<(String, bool)> {
    if !local_path(path) {
        return None;
    }
    let canonical = std::fs::canonicalize(path).ok()?;
    let value = canonical.to_str()?;
    let value = value.strip_prefix(r"\\?\").unwrap_or(value);
    if !local_path(value) {
        return None;
    }
    let metadata = std::fs::metadata(&canonical).ok()?;
    Some((value.into(), metadata.is_dir()))
}

/// What opening a reference does, decided on the resolved target.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Shell(String),
    Reveal(String),
}
fn target(path: &str) -> Option<Target> {
    let (resolved, folder) = resolve(path)?;
    Some(if folder {
        // The trailing separator keeps the shell from preferring a namesake program.
        Target::Shell(if resolved.ends_with('\\') {
            resolved
        } else {
            format!("{resolved}\\")
        })
    } else if opens_directly(&resolved) {
        Target::Shell(resolved)
    } else {
        Target::Reveal(path.into())
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn shell_open(path: &str) -> io::Result<()> {
    let target = wide(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: target.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: NUL-terminated buffers outlive the synchronous call on this STA.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Paths never contain quotes (see Shelf), so the argument cannot be broken out of.
fn reveal_command(explorer: &str, path: &str) -> String {
    format!("\"{explorer}\" /select,\"{path}\"")
}

fn reveal(path: &str) -> io::Result<()> {
    let mut system = [0u16; 32768];
    // SAFETY: bounded buffer for the system directory.
    let count = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            system.as_mut_ptr(),
            system.len() as u32,
        )
    } as usize;
    if count == 0 || count >= system.len() {
        return Err(io::Error::last_os_error());
    }
    let explorer = PathBuf::from(String::from_utf16_lossy(&system[..count]))
        .parent()
        .ok_or_else(|| io::Error::other("Dossier Windows introuvable"))?
        .join("explorer.exe")
        .to_string_lossy()
        .into_owned();
    let application = wide(&explorer);
    let mut command = wide(&reveal_command(&explorer, path));
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: fixed system executable, owned buffers, returned handles closed at once.
    unsafe {
        if CreateProcessW(
            application.as_ptr(),
            command.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    Ok(())
}

/// Balances COM on the worker thread, which owns it from its first open until it ends.
struct Apartment(bool);
impl Apartment {
    fn new() -> Self {
        // SAFETY: initializes only the calling thread.
        Self(unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok()
        })
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: paired with the successful initialization above, same thread.
            unsafe { CoUninitialize() }
        }
    }
}

fn run(job: Job, apartment: &mut Option<Apartment>) -> Event {
    let mut open = |id: u32, path: String, reveal_only: bool| {
        apartment.get_or_insert_with(Apartment::new);
        let chosen = match target(&path) {
            Some(_) if reveal_only => Target::Reveal(path),
            Some(chosen) => chosen,
            None => return Event::Gone(id),
        };
        let outcome = match chosen {
            Target::Shell(path) => shell_open(&path),
            Target::Reveal(path) => reveal(&path),
        };
        Event::Opened(outcome.err().map(|e| format!("Ouverture impossible : {e}")))
    };
    match job {
        Job::Load(path) => Event::Loaded(load(&path)),
        Job::Save(path, shelf) => Event::Saved(
            save(&path, &shelf)
                .err()
                .map(|e| format!("Enregistrement impossible : {e}")),
        ),
        Job::Add(candidates) => {
            let total = candidates.len();
            let paths: Vec<String> = candidates
                .into_iter()
                .filter(|path| resolve(path).is_some())
                .collect();
            Event::Resolved {
                refused: total - paths.len(),
                paths,
            }
        }
        Job::Check(entries) => Event::Checked(
            entries
                .into_iter()
                .filter(|(_, path)| resolve(path).is_none())
                .map(|(id, _)| id)
                .collect(),
        ),
        Job::Open(id, path) => open(id, path, false),
        Job::Reveal(id, path) => open(id, path, true),
    }
}

/// The system file dialog, shown while App is not borrowed so the island stays live.
pub(super) fn pick(folders: bool) -> windows::core::Result<Vec<String>> {
    // SAFETY: COM is balanced on this thread; every returned string is freed.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        struct Com;
        impl Drop for Com {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        let _com = Com;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = FOS_FORCEFILESYSTEM
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT
            | FOS_PATHMUSTEXIST
            | FOS_ALLOWMULTISELECT;
        options |= if folders {
            FOS_PICKFOLDERS
        } else {
            FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS
        };
        dialog.SetOptions(options)?;
        dialog.SetTitle(&HSTRING::from(if folders {
            "Dossiers à garder sous la main"
        } else {
            "Fichiers à garder sous la main"
        }))?;
        if let Err(e) = dialog.Show(None) {
            if e.code().0 as u32 == 0x800704c7 {
                return Ok(Vec::new()); // cancelled
            }
            return Err(e);
        }
        let items = dialog.GetResults()?;
        let mut paths = Vec::new();
        for index in 0..items.GetCount()?.min(BATCH as u32) {
            let raw = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            paths.push(path?);
        }
        Ok(paths)
    }
}

impl App {
    /// Drag and drop is accepted only while the module is on.
    pub(super) fn shelf_apply(&mut self) {
        let enabled = self.settings.modules.files_enabled;
        // SAFETY: toggles the drop flag of our own window.
        unsafe {
            DragAcceptFiles(self.hwnd, i32::from(enabled));
        }
        if !enabled {
            let view = &mut self.shelf;
            view.shelf = Shelf::default(); // the saved list stays on disk
            view.loaded = false;
            view.loading = false;
            view.broken = false;
            view.offset = 0;
            view.missing.clear();
            view.notice.clear();
        }
    }

    fn shelf_submit(&mut self, job: Job) -> bool {
        if self.shelf.worker.is_none() {
            let mut apartment = None;
            match worker::Worker::new("island-files", self.hwnd as isize, CHANGED, move |job| {
                run(job, &mut apartment)
            }) {
                Ok(worker) => self.shelf.worker = Some(worker),
                Err(error) => {
                    diagnostic(&format!("files worker unavailable: {error}"));
                    self.shelf.notice = "Fichiers indisponibles.".into();
                    return false;
                }
            }
        }
        let accepted = self.shelf.worker.as_ref().is_some_and(|w| w.submit(job));
        if !accepted {
            self.shelf.notice = "Occupé, réessayez.".into();
        }
        accepted
    }

    fn shelf_file(&self) -> Option<PathBuf> {
        self.shelf.path.clone().or_else(|| list_path().ok())
    }

    fn shelf_load(&mut self) {
        if self.shelf.loaded || self.shelf.loading {
            return;
        }
        if let Some(path) = self.shelf_file() {
            self.shelf.loading = self.shelf_submit(Job::Load(path));
        }
    }

    fn shelf_check(&mut self) {
        let entries: Vec<(u32, String)> = self
            .shelf
            .shelf
            .entries
            .iter()
            .map(|e| (e.id, e.path.clone()))
            .collect();
        if !entries.is_empty() {
            self.shelf_submit(Job::Check(entries));
        }
    }

    /// Called from every frame: reads the list and availability once per page opening.
    pub(super) fn shelf_sync(&mut self) {
        let visible = self.settings.modules.files_visible() && self.panel_ready();
        if visible == self.shelf.page_open {
            return;
        }
        self.shelf.page_open = visible;
        if visible {
            if !self.shelf.broken {
                self.shelf.notice.clear();
            }
            if self.shelf.loaded {
                self.shelf_check();
            } else {
                self.shelf_load();
            }
        }
    }

    /// Paths from a drop or from the dialog.
    pub(super) fn shelf_add(&mut self, mut paths: Vec<String>) {
        if !self.settings.modules.files_enabled || paths.is_empty() {
            return;
        }
        paths.truncate(BATCH);
        self.shelf_load(); // answered before the addition: one worker, in order
        self.shelf_submit(Job::Add(paths));
    }

    fn shelf_commit(&mut self, next: Shelf) -> bool {
        if self.shelf.broken || !self.shelf.loaded {
            return false;
        }
        let Some(path) = self.shelf_file() else {
            return false;
        };
        if !self.shelf_submit(Job::Save(path, next.clone())) {
            return false;
        }
        self.shelf.shelf = next;
        true
    }

    fn shelf_event(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Loaded(result) => {
                self.shelf.loading = false;
                match result {
                    Ok(shelf) => {
                        self.shelf.shelf = shelf;
                        self.shelf.loaded = true;
                        self.shelf.broken = false;
                        self.shelf_check();
                    }
                    Err(error) => {
                        diagnostic(&format!("files list refused: {error}"));
                        self.shelf.broken = true;
                        self.shelf.notice = "Liste illisible, conservée sans modification.".into();
                    }
                }
            }
            Event::Saved(error) => {
                if let Some(error) = error {
                    diagnostic(&error);
                    self.shelf.notice = error;
                }
            }
            Event::Resolved { paths, mut refused } => {
                let mut next = self.shelf.shelf.clone();
                let mut added = 0;
                let mut full = false;
                for path in paths.iter().rev() {
                    match next.add(path) {
                        Ok(()) => added += 1,
                        Err(Refusal::Full) => full = true,
                        Err(Refusal::NotLocal) => refused += 1,
                    }
                }
                if added > 0 && self.shelf_commit(next) {
                    self.shelf.offset = 0;
                    self.shelf.notice = if full {
                        "Liste pleine : retirez des références.".into()
                    } else if refused > 0 {
                        "Ajout partiel : chemins locaux seulement.".into()
                    } else {
                        String::new()
                    };
                    if !self.shelf.page_open {
                        let detail = format!("{added} référence(s)");
                        self.alerts_push(Kind::FileAdded, "Ajouté aux fichiers", detail);
                        self.frame()?;
                    }
                } else if !self.shelf.broken {
                    self.shelf.notice = if full {
                        "Liste pleine : retirez des références.".into()
                    } else {
                        "Aucun chemin local ajouté.".into()
                    };
                }
            }
            Event::Checked(missing) => self.shelf.missing = missing,
            Event::Gone(id) => {
                if !self.shelf.missing.contains(&id) {
                    self.shelf.missing.push(id);
                }
                self.shelf.notice = "Introuvable : original déplacé ou absent.".into();
            }
            Event::Opened(error) => {
                if let Some(error) = error {
                    diagnostic(&error);
                    self.shelf.notice = "Ouverture impossible.".into();
                }
            }
        }
        Ok(())
    }

    pub(super) fn shelf_changed(&mut self) -> io::Result<()> {
        while let Some(event) = self.shelf.worker.as_ref().and_then(|w| w.take()) {
            if self.settings.modules.files_enabled {
                self.shelf_event(event)?;
            }
        }
        if self.settings.modules.files_visible() && self.panel_ready() {
            self.navigation.pressed = None; // rows may have moved under a press
            self.render_key = None;
            self.frame()?;
        }
        Ok(())
    }

    fn shelf_row(&self, row: u8) -> Option<(u32, String)> {
        self.shelf
            .shelf
            .entries
            .get(self.shelf.offset + usize::from(row))
            .map(|e| (e.id, e.path.clone()))
    }

    pub(super) fn shelf_action(&mut self, action: Action) -> io::Result<()> {
        if !self.settings.modules.files_visible() || self.privacy_locked() {
            return Ok(());
        }
        self.privacy_touch();
        match action {
            Action::FilesAdd => return self.shelf_menu(),
            Action::FilesOpen(row) => {
                if let Some((id, path)) = self.shelf_row(row) {
                    self.shelf_submit(Job::Open(id, path));
                }
            }
            Action::FilesReveal(row) => {
                if let Some((id, path)) = self.shelf_row(row) {
                    self.shelf_submit(Job::Reveal(id, path));
                }
            }
            Action::FilesRemove(row) => {
                if let Some((id, _)) = self.shelf_row(row) {
                    let mut next = self.shelf.shelf.clone();
                    next.remove(id);
                    if self.shelf_commit(next) {
                        self.shelf.notice = "Référence retirée. L'original est intact.".into();
                    }
                }
            }
            Action::PreviousItems => {
                self.shelf.offset = self.shelf.offset.saturating_sub(usize::from(ITEM_ROWS));
            }
            Action::NextItems
                if self.shelf.offset + usize::from(ITEM_ROWS) < self.shelf.shelf.entries.len() =>
            {
                self.shelf.offset += usize::from(ITEM_ROWS);
            }
            _ => {}
        }
        let rows = usize::from(ITEM_ROWS);
        let last = self.shelf.shelf.entries.len().saturating_sub(1) / rows * rows;
        self.shelf.offset = self.shelf.offset.min(last);
        self.render_key = None;
        self.frame()
    }

    fn shelf_menu(&mut self) -> io::Result<()> {
        // SAFETY: owned synchronous popup with two fixed commands, destroyed on every path.
        let choice = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Err(io::Error::last_os_error());
            }
            if AppendMenuW(menu, MF_STRING, 1, w!("Fichiers…")) == 0
                || AppendMenuW(menu, MF_STRING, 2, w!("Dossiers…")) == 0
            {
                let error = io::Error::last_os_error();
                DestroyMenu(menu);
                return Err(error);
            }
            let _skin = crate::dark_menu::apply(menu);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                self.bounds.left + (268.0 * self.scale) as i32,
                self.bounds.top + (63.0 * self.scale) as i32,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            choice
        };
        if matches!(choice, 1 | 2) {
            // Collapse first; the dialog is opened from the message loop, not from here.
            self.set_expanded(false)?;
            self.release_keyboard_focus(false);
            // SAFETY: payload is only the fixed folder flag.
            unsafe {
                PostMessageW(self.hwnd, PICK, usize::from(choice == 2), 0);
            }
        }
        Ok(())
    }

    /// Opens the Files page from the tray menu or a tile.
    pub(super) fn open_files_page(&mut self) {
        self.settings.modules.navigate(Page::Files);
    }

    pub(super) fn shelf_shutdown(&mut self) {
        // SAFETY: our window stops accepting drops before it is destroyed.
        unsafe {
            DragAcceptFiles(self.hwnd, 0);
        }
        self.shelf.worker = None; // finishes an accepted save, then joins
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("island-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_roundtrip_keeps_originals_and_an_invalid_file() {
        let dir = directory("shelf");
        let original = dir.join("note.txt");
        std::fs::write(&original, "contenu").unwrap();
        let program = dir.join("outil.cmd");
        std::fs::write(&program, "rem").unwrap();
        let list = dir.join("files.ini");

        assert_eq!(load(&list).unwrap(), Shelf::default());
        let mut shelf = Shelf::default();
        shelf.add(original.to_str().unwrap()).unwrap();
        save(&list, &shelf).unwrap();
        assert_eq!(load(&list).unwrap(), shelf);
        // Removing the reference leaves the original exactly as it was.
        shelf.remove(shelf.entries[0].id);
        save(&list, &shelf).unwrap();
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "contenu");

        std::fs::write(&list, "invalide").unwrap();
        assert!(load(&list).is_err());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "invalide");

        assert!(matches!(
            target(original.to_str().unwrap()),
            Some(Target::Shell(_))
        ));
        assert!(matches!(
            target(program.to_str().unwrap()),
            Some(Target::Reveal(_))
        ));
        assert!(
            matches!(target(dir.to_str().unwrap()), Some(Target::Shell(p)) if p.ends_with('\\'))
        );
        assert!(target(dir.join("absent.txt").to_str().unwrap()).is_none());
        assert!(resolve(r"\\serveur\partage\a.txt").is_none());
        assert_eq!(
            reveal_command(r"C:\Windows\explorer.exe", r"C:\a b\c.txt"),
            "\"C:\\Windows\\explorer.exe\" /select,\"C:\\a b\\c.txt\""
        );

        for file in [original, program, list] {
            std::fs::remove_file(file).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn additions_are_saved_and_a_broken_list_is_never_overwritten() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        let dir = directory("shelf-app");
        let file = dir.join("photo.png");
        std::fs::write(&file, "x").unwrap();
        let list = dir.join("files.ini");
        let added = |app: &mut App, condition: &dyn Fn(&App) -> bool| {
            let started = Instant::now();
            while !condition(app) {
                app.shelf_changed().unwrap();
                assert!(started.elapsed().as_secs() < 5, "no worker answer");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        for broken in [false, true] {
            if broken {
                std::fs::write(&list, "cassé").unwrap();
            }
            // Null window: no frame, no drag flag; the worker is real.
            let mut app = App::for_window(null_mut());
            app.hidden = true;
            app.shelf.path = Some(list.clone());
            app.shelf_add(vec![
                file.to_str().unwrap().into(),
                dir.join("absent.txt").to_str().unwrap().into(),
            ]);
            if broken {
                added(&mut app, &|a| a.shelf.broken && !a.shelf.notice.is_empty());
                drop(app);
                assert_eq!(std::fs::read_to_string(&list).unwrap(), "cassé");
            } else {
                added(&mut app, &|a| a.shelf.shelf.entries.len() == 1);
                drop(app); // joins the worker after the accepted save
                assert_eq!(load(&list).unwrap().entries.len(), 1);
            }
        }
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(list).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
