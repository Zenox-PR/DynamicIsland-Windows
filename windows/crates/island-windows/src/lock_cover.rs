//! Album cover as the Windows lock-screen picture. Opt-in: the user's picture is replaced
//! while music plays and put back afterwards. A marker on disk survives a crash.
use super::{worker::Worker, *};
use island_core::media::{Artwork, Playback};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use windows::{
    Foundation::Uri,
    Storage::{StorageFile, Streams::DataReader},
    System::UserProfile::LockScreen,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::HSTRING,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

pub(super) const TIMER: usize = 14;
pub(super) const DONE: u32 = WM_APP + 17;
/// A new track is written once its cover has stopped changing.
const SETTLE_MS: u32 = 1_500;
/// A pause or a gap between two tracks does not bring the old picture back at once.
const GRACE_MS: u32 = 20_000;
const MARKER: &str = "restore.ini";
const COVERS: [&str; 2] = ["cover-a.bmp", "cover-b.bmp"];
const PICTURES: [&str; 4] = ["png", "jpg", "bmp", "gif"];
const LARGEST: u64 = 64 * 1024 * 1024;

/// What the lock screen offers, so that the logic is tested without touching the real one.
pub(super) trait Screen {
    /// File Windows took the current picture from, when it still knows it.
    fn original(&self) -> Option<PathBuf>;
    /// Bytes of the picture in force.
    fn current(&self) -> io::Result<Vec<u8>>;
    fn set(&self, path: &Path) -> io::Result<()>;
    /// Spotlight or a slideshow: Windows chooses the picture, we leave it alone.
    fn managed(&self) -> bool;
}

/// What must survive a crash to give the user their picture back.
#[derive(Debug, Default, PartialEq)]
struct Marker {
    original: Option<PathBuf>,
    /// Fingerprint of the picture we put there, to see whether the user changed it since.
    shown: Option<u64>,
    /// Which of the two cover files is written next.
    second: bool,
}
impl Marker {
    fn read(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join(MARKER)).ok()?;
        let mut marker = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "original" if !value.is_empty() => marker.original = Some(value.into()),
                "shown" => marker.shown = u64::from_str_radix(value, 16).ok(),
                "second" => marker.second = value == "true",
                _ => {}
            }
        }
        Some(marker)
    }
    fn write(&self, dir: &Path) -> io::Result<()> {
        let original = self.original.as_deref().and_then(Path::to_str);
        let shown = self.shown.map_or(String::new(), |h| format!("{h:x}"));
        let temporary = dir.join("restore.tmp");
        std::fs::write(
            &temporary,
            format!(
                "original={}\nshown={shown}\nsecond={}\n",
                original.unwrap_or(""),
                self.second
            ),
        )?;
        std::fs::rename(temporary, dir.join(MARKER))
    }
}

/// FNV-1a, stable across versions of the application.
fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'B', b'M', ..] => "bmp",
        [b'G', b'I', b'F', ..] => "gif",
        _ => "jpg",
    }
}

/// One of the two files we write, however Windows spells the folder.
fn is_cover(dir: &Path, path: &Path) -> bool {
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    COVERS
        .iter()
        .any(|name| lower(&dir.join(name)) == lower(path))
}

fn saved_copy(dir: &Path) -> Option<PathBuf> {
    PICTURES
        .iter()
        .map(|kind| dir.join(format!("saved.{kind}")))
        .find(|path| path.is_file())
}

pub(super) fn pending(dir: &Path) -> bool {
    dir.join(MARKER).is_file()
}

/// Puts `cover` on the lock screen, after remembering what was there.
pub(super) fn show(dir: &Path, screen: &dyn Screen, cover: &[u8]) -> io::Result<()> {
    if screen.managed() {
        return Err(io::Error::other(
            "Windows choisit l'image de verrouillage (À la une ou diaporama)",
        ));
    }
    std::fs::create_dir_all(dir)?;
    let current = screen.current()?;
    let from = screen.original();
    let from_us = from.as_deref().is_some_and(|path| is_cover(dir, path));
    let mut marker = match Marker::read(dir) {
        Some(marker) if from_us || marker.shown == Some(fingerprint(&current)) => marker,
        previous => {
            // The picture on screen is the user's: keep a copy before touching it.
            let second = previous.is_some_and(|marker| marker.second);
            if !from_us {
                for kind in PICTURES {
                    let _ = std::fs::remove_file(dir.join(format!("saved.{kind}")));
                }
                std::fs::write(dir.join(format!("saved.{}", extension(&current))), &current)?;
            }
            Marker {
                original: from.filter(|_| !from_us),
                shown: None,
                second,
            }
        }
    };
    let path = dir.join(COVERS[usize::from(marker.second)]);
    std::fs::write(&path, cover)?;
    marker.second = !marker.second;
    marker.shown = None;
    marker.write(dir)?; // before the change: a crash in between stays recoverable
    screen.set(&path)?;
    marker.shown = screen.current().ok().map(|bytes| fingerprint(&bytes));
    marker.write(dir)
}

/// Gives the user's picture back, unless they chose another one in the meantime.
/// A failure keeps the marker, so that the next attempt can still succeed.
pub(super) fn restore(dir: &Path, screen: &dyn Screen) -> io::Result<()> {
    let Some(marker) = Marker::read(dir) else {
        return Ok(());
    };
    if !screen.managed() {
        let ours = screen.original().is_some_and(|path| is_cover(dir, &path))
            || marker.shown == Some(fingerprint(&screen.current()?));
        if ours {
            let source = marker
                .original
                .filter(|path| path.is_file())
                .or_else(|| saved_copy(dir));
            if let Some(source) = source {
                screen.set(&source)?;
            }
        }
    }
    // The saved copy stays: Windows may name it as the source of the restored picture.
    std::fs::remove_file(dir.join(MARKER))?;
    for name in COVERS {
        let _ = std::fs::remove_file(dir.join(name));
    }
    Ok(())
}

/// The real lock screen, only ever used from the worker thread.
struct Windows;

fn failed(error: windows::core::Error) -> io::Error {
    io::Error::other(error.message())
}

impl Screen for Windows {
    fn original(&self) -> Option<PathBuf> {
        let uri = LockScreen::OriginalImageFile().ok()?;
        if uri.SchemeName().ok()? != "file" {
            return None;
        }
        let path = Uri::UnescapeComponent(&uri.Path().ok()?)
            .ok()?
            .to_string_lossy();
        Some(path.trim_start_matches('/').replace('/', "\\").into())
    }
    fn current(&self) -> io::Result<Vec<u8>> {
        let read = || -> windows::core::Result<Vec<u8>> {
            let stream = LockScreen::GetImageStream()?;
            let size = stream.Size()?.min(LARGEST) as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            let mut bytes = vec![0; reader.LoadAsync(size)?.join()? as usize];
            reader.ReadBytes(&mut bytes)?;
            Ok(bytes)
        };
        let bytes = read().map_err(failed)?;
        if bytes.is_empty() {
            return Err(io::Error::other("image de verrouillage illisible"));
        }
        Ok(bytes)
    }
    fn set(&self, path: &Path) -> io::Result<()> {
        let path = HSTRING::from(path.as_os_str());
        let change = || -> windows::core::Result<()> {
            let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
            LockScreen::SetImageFileAsync(&file)?.join()
        };
        change().map_err(failed)
    }
    fn managed(&self) -> bool {
        managed()
    }
}

/// Read-only look at the two settings under which Windows picks the picture itself.
pub(super) fn managed() -> bool {
    let on = |key: windows_sys::core::PCWSTR, name: windows_sys::core::PCWSTR| {
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: bounded read of one DWORD into local storage.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        status == ERROR_SUCCESS && value == 1
    };
    on(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager"),
        w!("RotatingLockScreenEnabled"),
    ) || on(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Lock Screen"),
        w!("SlideshowEnabled"),
    )
}

/// Tests and benches use their own settings file and never touch the real lock screen.
pub(super) fn allowed() -> bool {
    !cfg!(test) && std::env::var_os("ISLAND_SETTINGS_PATH").is_none()
}

fn folder() -> io::Result<PathBuf> {
    Ok(preferences::path()?.with_file_name("lockscreen"))
}

/// What the next picture shows.
#[derive(Clone, Debug)]
pub(super) struct Cover {
    pub title: String,
    pub artist: String,
    pub art: Arc<Artwork>,
}
pub(super) type Key = (String, String, usize);
impl Cover {
    fn key(&self) -> Key {
        (
            self.title.clone(),
            self.artist.clone(),
            Arc::as_ptr(&self.art) as usize,
        )
    }
}

enum Job {
    Show(Cover, (i32, i32)),
    Restore,
}

/// A 24-bit bitmap of the drawn picture: the size of the screen, without transparency.
fn bitmap(width: i32, height: i32, pixels: &[u32]) -> Vec<u8> {
    let row = (width as usize * 3).next_multiple_of(4);
    let size = 54 + row * height as usize;
    let mut file = vec![0; 54];
    file.reserve(size - 54);
    file[..2].copy_from_slice(b"BM");
    file[2..6].copy_from_slice(&(size as u32).to_le_bytes());
    file[10..14].copy_from_slice(&54u32.to_le_bytes());
    file[14..18].copy_from_slice(&40u32.to_le_bytes());
    file[18..22].copy_from_slice(&width.to_le_bytes());
    file[22..26].copy_from_slice(&height.to_le_bytes()); // positive: bottom row first
    file[26..28].copy_from_slice(&1u16.to_le_bytes());
    file[28..30].copy_from_slice(&24u16.to_le_bytes());
    for line in pixels.chunks_exact(width as usize).rev() {
        for pixel in line {
            file.extend_from_slice(&pixel.to_le_bytes()[..3]);
        }
        file.resize(file.len() + row - width as usize * 3, 0);
    }
    file
}

fn render(cover: &Cover, (width, height): (i32, i32)) -> io::Result<Vec<u8>> {
    let mut surface = Surface::new(width, height)?;
    surface.draw_ambient(
        &ambient_view::Content {
            title: cover.title.clone(),
            artist: cover.artist.clone(),
            art: Some(cover.art.clone()),
            time: String::new(),
            date: String::new(),
        },
        true,
    )?;
    Ok(bitmap(width, height, surface.raster()))
}

fn start(hwnd: isize) -> io::Result<Worker<Job, io::Result<()>>> {
    let mut initialized = false;
    Worker::new("island-lock", hwnd, DONE, move |job| {
        if !initialized {
            // SAFETY: this thread is ours and keeps its apartment until it ends.
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(failed)?;
            initialized = true;
        }
        let dir = folder()?;
        match job {
            Job::Show(cover, size) => show(&dir, &Windows, &render(&cover, size)?),
            Job::Restore => restore(&dir, &Windows),
        }
    })
}

#[derive(Default)]
pub(super) struct View {
    worker: Option<Worker<Job, io::Result<()>>>,
    /// The latest thing the player asks for, and what was last handed to the worker.
    wanted: Option<Key>,
    sent: Option<Key>,
}

impl App {
    fn lock_enabled(&self) -> bool {
        self.settings.appearance.lock_cover && self.settings.modules.media_enabled
    }

    /// Music with a cover, playing: the only thing that may replace the picture.
    fn lock_wanted(&self) -> Option<Cover> {
        if !self.lock_enabled() {
            return None;
        }
        let session =
            self.media_view.snapshot.active().filter(|s| {
                s.playback == Playback::Playing && s.kind.as_deref() != Some("Vidéo")
            })?;
        Some(Cover {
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
            art: session.artwork.clone()?,
        })
    }

    fn lock_timer(&self, delay: Option<u32>) {
        if self.hwnd.is_null() {
            return;
        }
        // SAFETY: private timer on our HWND; setting it again replaces the delay.
        unsafe {
            match delay {
                Some(delay) => {
                    SetTimer(self.hwnd, TIMER, delay, None);
                }
                None => {
                    KillTimer(self.hwnd, TIMER);
                }
            }
        }
    }

    fn lock_submit(&mut self, job: Job) -> io::Result<bool> {
        if !allowed() {
            return Ok(true);
        }
        if self.lock.worker.is_none() {
            self.lock.worker = Some(start(self.hwnd as isize)?);
        }
        Ok(self.lock.worker.as_ref().is_some_and(|w| w.submit(job)))
    }

    /// Follows the player and the settings; nothing is written before the delay.
    pub(super) fn lock_sync(&mut self) -> io::Result<()> {
        if !self.lock_enabled() {
            self.lock.wanted = None;
            // Turned off on purpose: give the picture back now.
            if self.lock.sent.is_some() {
                self.lock_timer(None);
                if self.lock_submit(Job::Restore)? {
                    self.lock.sent = None;
                } else {
                    self.lock_timer(Some(SETTLE_MS));
                }
            }
            return Ok(());
        }
        let key = self.lock_wanted().map(|cover| cover.key());
        if key != self.lock.wanted {
            self.lock.wanted = key;
            self.lock_timer(if self.lock.wanted == self.lock.sent {
                None
            } else if self.lock.wanted.is_some() {
                Some(SETTLE_MS)
            } else {
                Some(GRACE_MS)
            });
        }
        Ok(())
    }

    pub(super) fn lock_tick(&mut self) -> io::Result<()> {
        self.lock_timer(None);
        let cover = self.lock_wanted();
        let key = cover.as_ref().map(Cover::key);
        if key == self.lock.sent {
            return Ok(());
        }
        let job = match cover {
            // SAFETY: parameterless metrics of the primary screen, in physical pixels.
            Some(cover) => Job::Show(cover, unsafe {
                (
                    GetSystemMetrics(SM_CXSCREEN).clamp(640, 3840),
                    GetSystemMetrics(SM_CYSCREEN).clamp(480, 2160),
                )
            }),
            None => Job::Restore,
        };
        if self.lock_submit(job)? {
            self.lock.sent = key;
        } else {
            self.lock_timer(Some(SETTLE_MS));
        }
        Ok(())
    }

    pub(super) fn lock_done(&mut self) {
        while let Some(result) = self.lock.worker.as_ref().and_then(Worker::take) {
            if let Err(error) = result {
                diagnostic(&format!("lock screen unchanged: {error}"));
            }
        }
    }

    /// A marker left by a crash or a forced stop: give the picture back.
    pub(super) fn lock_recover(&mut self) -> io::Result<()> {
        if allowed() && pending(&folder()?) {
            self.lock_submit(Job::Restore)?;
        }
        Ok(())
    }

    /// Quit or end of the Windows session: waits until the picture is back.
    pub(super) fn lock_shutdown(&mut self) {
        self.lock_timer(None);
        let Some(worker) = self.lock.worker.take() else {
            return;
        };
        while !worker.submit(Job::Restore) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        drop(worker); // finishes the accepted jobs, then joins
        self.lock.sent = None;
        self.lock.wanted = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::media::{Session, Snapshot};
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake {
        picture: RefCell<Vec<u8>>,
        from: RefCell<Option<PathBuf>>,
        managed: Cell<bool>,
        refuses: Cell<bool>,
    }
    impl Fake {
        /// The user picks a picture in Windows Settings.
        fn choose(&self, path: &Path, bytes: &[u8]) {
            std::fs::write(path, bytes).unwrap();
            self.set(path).unwrap();
        }
        fn picture(&self) -> Vec<u8> {
            self.picture.borrow().clone()
        }
        fn from(&self) -> PathBuf {
            self.from.borrow().clone().unwrap()
        }
    }
    impl Screen for Fake {
        fn original(&self) -> Option<PathBuf> {
            self.from.borrow().clone()
        }
        fn current(&self) -> io::Result<Vec<u8>> {
            Ok(self.picture())
        }
        fn set(&self, path: &Path) -> io::Result<()> {
            if self.refuses.get() {
                return Err(io::Error::other("refused"));
            }
            *self.picture.borrow_mut() = std::fs::read(path)?;
            *self.from.borrow_mut() = Some(path.into());
            Ok(())
        }
        fn managed(&self) -> bool {
            self.managed.get()
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("island-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ours")).unwrap();
        dir
    }

    #[test]
    fn the_user_picture_comes_back_whatever_happens_in_between() {
        let root = scratch("cycle");
        let dir = root.join("ours");
        let holiday = root.join("holiday.png");
        let screen = Fake::default();
        screen.choose(&holiday, b"\x89PNG holiday");

        // Two tracks, then silence.
        show(&dir, &screen, b"BM first").unwrap();
        assert_eq!(screen.picture(), b"BM first");
        show(&dir, &screen, b"BM second").unwrap();
        assert_eq!(screen.picture(), b"BM second");
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), holiday);
        assert!(!pending(&dir) && !dir.join(COVERS[0]).exists());

        // The user changes the picture while a cover is shown: theirs stays.
        show(&dir, &screen, b"BM third").unwrap();
        let sea = root.join("sea.jpg");
        screen.choose(&sea, b"jpeg sea");
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), sea);

        // Same, but the music goes on: the new picture is the one remembered.
        show(&dir, &screen, b"BM fourth").unwrap();
        screen.choose(&holiday, b"\x89PNG holiday");
        show(&dir, &screen, b"BM fifth").unwrap();
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), holiday);

        // The original file is gone: the saved copy is used, and is safe to build on.
        show(&dir, &screen, b"BM sixth").unwrap();
        std::fs::remove_file(&holiday).unwrap();
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.picture(), b"\x89PNG holiday");
        assert!(screen.from().is_file());
        show(&dir, &screen, b"BM seventh").unwrap();
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.picture(), b"\x89PNG holiday");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_crash_a_refusal_or_spotlight_never_loses_the_picture() {
        let root = scratch("crash");
        let dir = root.join("ours");
        let holiday = root.join("holiday.png");
        let screen = Fake::default();
        screen.choose(&holiday, b"\x89PNG holiday");
        assert!(restore(&dir, &screen).is_ok(), "nothing was ever replaced");

        // Stopped just after the change, before the fingerprint was written.
        show(&dir, &screen, b"BM cover").unwrap();
        let mut marker = Marker::read(&dir).unwrap();
        marker.shown = None;
        marker.write(&dir).unwrap();
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), holiday);

        // Stopped just before the change: nothing to undo.
        screen.refuses.set(true);
        assert!(show(&dir, &screen, b"BM cover").is_err());
        assert!(pending(&dir));
        screen.refuses.set(false);
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), holiday);

        // Windows refuses to give the picture back: the next attempt still can.
        show(&dir, &screen, b"BM cover").unwrap();
        screen.refuses.set(true);
        assert!(restore(&dir, &screen).is_err());
        assert!(pending(&dir));
        screen.refuses.set(false);
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.from(), holiday);

        // Spotlight: never replaced, and never overwritten by a late restore.
        screen.managed.set(true);
        assert!(show(&dir, &screen, b"BM cover").is_err());
        assert_eq!(screen.from(), holiday);
        screen.managed.set(false);
        show(&dir, &screen, b"BM cover").unwrap();
        screen.managed.set(true);
        restore(&dir, &screen).unwrap();
        assert_eq!(screen.picture(), b"BM cover");
        assert!(!pending(&dir));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_playing_music_with_a_cover_is_wanted() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        assert!(!allowed(), "tests never touch the real lock screen");
        let mut app = App::for_window(null_mut());
        let art = Arc::new(Artwork {
            width: 2,
            height: 2,
            bgra: vec![200; 16],
        });
        let mut session = Session {
            id: 1,
            playback: Playback::Playing,
            kind: Some("Musique".into()),
            title: "Titre".into(),
            artwork: Some(art),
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
        assert!(app.lock_wanted().is_none(), "off until the user asks");
        app.settings.appearance.lock_cover = true;
        assert!(app.lock_wanted().is_some());
        app.settings.modules.media_enabled = false;
        assert!(app.lock_wanted().is_none());
        app.settings.modules.media_enabled = true;
        session.playback = Playback::Paused;
        play(&mut app, &session);
        assert!(app.lock_wanted().is_none());
        session.playback = Playback::Playing;
        session.kind = Some("Vidéo".into());
        play(&mut app, &session);
        assert!(app.lock_wanted().is_none());
        session.kind = None;
        session.artwork = None;
        play(&mut app, &session);
        assert!(app.lock_wanted().is_none(), "no cover, nothing to show");

        // What is handed to the worker, and when. No window: the delays are run by hand.
        session.artwork = Some(Arc::new(Artwork {
            width: 2,
            height: 2,
            bgra: vec![90; 16],
        }));
        play(&mut app, &session);
        app.lock_sync().unwrap();
        assert!(app.lock.wanted.is_some() && app.lock.sent.is_none());
        app.lock_tick().unwrap();
        assert_eq!(app.lock.sent, app.lock.wanted);
        // A pause waits for the delay before giving the picture back...
        session.playback = Playback::Paused;
        play(&mut app, &session);
        app.lock_sync().unwrap();
        assert!(app.lock.wanted.is_none() && app.lock.sent.is_some());
        app.lock_tick().unwrap();
        assert!(app.lock.sent.is_none());
        // ...but turning the option off does it at once.
        session.playback = Playback::Playing;
        play(&mut app, &session);
        app.lock_sync().unwrap();
        app.lock_tick().unwrap();
        app.settings.appearance.lock_cover = false;
        app.lock_sync().unwrap();
        assert!(app.lock.sent.is_none() && app.lock.wanted.is_none());
        assert!(app.lock.worker.is_none(), "no thread touched Windows");
    }

    /// Changes the real lock screen for a moment and gives it back. Run on purpose only,
    /// with the folder for its files in ISLAND_REAL_LOCK_SCREEN.
    #[test]
    #[ignore = "changes the real lock screen, then restores it"]
    fn real_lock_screen_round_trip() {
        let Some(dir) = std::env::var_os("ISLAND_REAL_LOCK_SCREEN").map(PathBuf::from) else {
            return;
        };
        // SAFETY: this test thread keeps its apartment until it ends.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.unwrap();
        assert!(
            !managed(),
            "Spotlight or a slideshow is on: nothing to test"
        );
        std::fs::create_dir_all(&dir).unwrap();
        let from = Windows.original().expect("a picture file to return to");
        assert!(from.is_file(), "{from:?}");
        let before = Windows.current().unwrap();
        std::fs::write(dir.join("before.img"), &before).unwrap();
        let cover = |title: &str, shade: u8| Cover {
            title: title.into(),
            artist: "Essai Dynamic Island".into(),
            art: Arc::new(Artwork {
                width: 2,
                height: 2,
                bgra: [shade, 90, 160, 255].repeat(4),
            }),
        };
        let work = dir.join("work");
        let started = Instant::now();
        let first = render(&cover("Premier morceau", 220), (1920, 1080))
            .and_then(|bytes| show(&work, &Windows, &bytes))
            .and_then(|()| Windows.current());
        let first_ms = started.elapsed().as_millis();
        let second = render(&cover("Second morceau", 40), (1920, 1080))
            .and_then(|bytes| show(&work, &Windows, &bytes))
            .and_then(|()| Windows.current());
        // Always given back, whatever happened above.
        let restored = restore(&work, &Windows);
        let after = Windows.current().unwrap();
        restored.unwrap();
        let (first, second) = (first.unwrap(), second.unwrap());
        std::fs::write(dir.join("during.img"), &second).unwrap();
        println!(
            "first change {first_ms} ms; {} -> {} -> {} -> {} bytes; back to {:?}",
            before.len(),
            first.len(),
            second.len(),
            after.len(),
            Windows.original()
        );
        assert!(first != before && second != first, "the picture changed");
        assert_eq!(after, before, "the same picture is back");
        assert_eq!(Windows.original(), Some(from));
        assert!(!pending(&work));
    }

    /// An original picture: sky, sun and two hills.
    fn sunset(width: u32, height: u32) -> Artwork {
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        let shape = f64::from(width) / f64::from(height);
        for y in 0..height {
            for x in 0..width {
                let (u, v) = (
                    f64::from(x) / f64::from(width),
                    f64::from(y) / f64::from(height),
                );
                let rgb = if v > 0.78 + 0.07 * (u * 7.0).sin() {
                    0x1b1446
                } else if v > 0.66 + 0.09 * (u * 5.0 + 2.0).sin() {
                    0x55246b
                } else if ((u - 0.62) * shape).hypot(v - 0.44) < 0.17 {
                    0xffd36b
                } else {
                    island_ui::mix(0x2b3a8f, 0xff7a59, v / 0.75)
                };
                bgra.extend([rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 255]);
            }
        }
        Artwork {
            width,
            height,
            bgra,
        }
    }

    /// Averaged down, as a player does: edges are smooth, not stair-stepped.
    fn shrunk(art: &Artwork, factor: u32) -> Artwork {
        let (width, height) = (art.width / factor, art.height / factor);
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                for channel in 0..4 {
                    let sum: u32 = (0..factor * factor)
                        .map(|i| {
                            let (px, py) = (x * factor + i % factor, y * factor + i / factor);
                            u32::from(art.bgra[((py * art.width + px) * 4 + channel) as usize])
                        })
                        .sum();
                    bgra.push((sum / (factor * factor)) as u8);
                }
            }
        }
        Artwork {
            width,
            height,
            bgra,
        }
    }

    #[test]
    fn the_picture_is_a_plain_bitmap_of_the_screen() {
        // It draws with GDI objects, which other tests count.
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // Three pixels wide: each row is padded to four bytes.
        let pixels = [
            0xff0000ff, 0xff00ff00, 0xffff0000, 0xff000000, 0xff111111, 0xff222222,
        ];
        let file = bitmap(3, 2, &pixels);
        assert_eq!(file.len(), 54 + 12 * 2);
        assert_eq!(&file[..2], b"BM");
        assert_eq!(&file[54..57], [0, 0, 0], "bottom row first");
        assert_eq!(&file[66..69], [0xff, 0, 0], "blue, green, red");
        assert_eq!(extension(&file), "bmp");

        let cover = Cover {
            title: "Titre".into(),
            artist: "Artiste".into(),
            art: Arc::new(Artwork {
                width: 2,
                height: 2,
                bgra: vec![200; 16],
            }),
        };
        let drawn = render(&cover, (1280, 720)).unwrap();
        assert_eq!(drawn.len(), 54 + 1280 * 3 * 720);
        if let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR") {
            // A cover that looks like one, to judge the picture by eye.
            let example = Cover {
                title: "Coucher de soleil".into(),
                artist: "Artiste d'exemple".into(),
                art: Arc::new(sunset(600, 600)),
            };
            let started = Instant::now();
            let drawn = render(&example, (1920, 1080)).unwrap();
            println!("1920x1080 drawn in {} ms", started.elapsed().as_millis());
            let started = Instant::now();
            render(&example, (3840, 2160)).unwrap();
            println!("3840x2160 drawn in {} ms", started.elapsed().as_millis());
            let folder = PathBuf::from(dir);
            std::fs::write(folder.join("lock-cover.bmp"), drawn).unwrap();
            // The size a web browser hands to Windows.
            let small = Cover {
                art: Arc::new(shrunk(&sunset(600, 336), 4)),
                ..example
            };
            let drawn = render(&small, (1920, 1080)).unwrap();
            std::fs::write(folder.join("lock-cover-web.bmp"), drawn).unwrap();
        }
    }
}
