//! Settings window in the manner of macOS: a sidebar, grouped rows, switches and segmented
//! controls, each change applied at once. The controls are the standard Win32 ones, painted
//! by us, so that the keyboard and screen readers keep working. Autostart is opt-in.
use super::*;
use island_core::{
    appearance::{Accent, Appearance, Motion, ZOOMS},
    timer::Config,
};
use island_ui::{navigation as nav, theme};
use std::collections::VecDeque;
use windows_sys::Win32::{
    Graphics::Dwm::DwmSetWindowAttribute,
    System::Registry::*,
    UI::Controls::{BST_CHECKED, EM_SETLIMITTEXT},
};

pub(super) const SUBMIT: u32 = WM_APP + 13;
/// Push-button state bit of BM_GETSTATE, absent from the bindings.
const BST_PUSHED: u32 = 4;

// Switches.
const HOVER_OPEN: i32 = 304;
const COMPACT_INFO: i32 = 305;
const AMBIENT: i32 = 306;
/// Two radio buttons: the small player of Windows alone, or the large cover.
const LOCK_SIZE: i32 = 370;
const ALERTS: i32 = 303;
const PROTECT: i32 = 307;
const AUTOSTART: i32 = 340;
const MODULE: i32 = 310; // six consecutive switches, catalog order
// Fields.
const DURATION: i32 = 320; // four consecutive edits
const HOTKEY: i32 = 330;
const CLICK_THROUGH: i32 = 308;
// Buttons.
const CLEAR: i32 = 350;
const RECENTER: i32 = 351;
const RESET: i32 = 352;
const FACE_SETUP: i32 = 353;
const STATUS: i32 = 360;
// Segmented controls and accent dots: consecutive radio buttons.
const ZOOM: i32 = 400;
const ACCENT: i32 = 410;
const MOTION: i32 = 420;
const TAB: i32 = 430;
const LABEL: i32 = 500; // static texts, never addressed one by one

const WINDOW_BG: u32 = 0x1e1e1e;
const SIDEBAR_BG: u32 = 0x282828;
const CARD_BG: u32 = 0x2c2c2e;
const FIELD_BG: u32 = 0x3a3a3c;
const SEPARATOR: u32 = 0x3f3f42;
const PRIMARY: u32 = 0xffffff;
const SECONDARY: u32 = 0x98989d;
const DESTRUCTIVE: u32 = 0xff6961;

const CLIENT: (i32, i32) = (720, 560);
const SIDEBAR: i32 = 188;
/// Cards: left edge, width and row height.
const CARD: (i32, i32, i32) = (208, 492, 42);

/// Sidebar entries: name, icon-font glyph and chip colour.
const PAGES: [(&str, &str, u32); 5] = [
    ("Général", "\u{E713}", 0x8e8e93),
    ("Apparence", "\u{E790}", 0x0a84ff),
    ("Modules", "\u{E71D}", 0xbf5af2),
    ("Minuteurs", "\u{E916}", 0xff9f0a),
    ("Confidentialité", "\u{E72E}", 0x30d158),
];
/// Top and number of rows of the cards of each page.
fn cards(page: usize) -> &'static [(i32, i32)] {
    match page {
        0 => &[(64, 6), (328, 2)],
        1 => &[(64, 3)],
        2 => &[(64, 6)],
        3 => &[(64, 4)],
        _ => &[(64, 2)],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Values {
    pub appearance: Appearance,
    pub modules: [bool; 6],
    pub timer: Config,
    pub shortcut: String,
    /// None when this session may not touch the registry.
    pub autostart: Option<bool>,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Request {
    Save(Values),
    ClearHistory,
    Recenter,
    Reset,
    /// Windows' own page for face, fingerprint and PIN.
    FaceSetup,
    /// The window came back to the front: the tray menu may have changed something.
    Refresh,
}

struct Fonts {
    body: HFONT,
    title: HFONT,
    small: HFONT,
    icon: HFONT,
}
impl Fonts {
    fn new(dpi: u32) -> io::Result<Self> {
        let make = |size: i32, weight: i32, face: *const u16| {
            // SAFETY: constant face name; the font is owned by the returned set.
            unsafe {
                CreateFontW(
                    -scaled(size, dpi),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    face,
                )
            }
        };
        let fonts = Self {
            body: make(14, 400, w!("Segoe UI Variable Text")),
            title: make(22, 600, w!("Segoe UI Variable Display")),
            small: make(12, 400, w!("Segoe UI Variable Text")),
            icon: make(12, 400, w!("Segoe Fluent Icons")),
        };
        if [fonts.body, fonts.title, fonts.small, fonts.icon]
            .iter()
            .any(|font| font.is_null())
        {
            return Err(io::Error::last_os_error());
        }
        Ok(fonts)
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: our own fonts, never left selected in a device context.
        unsafe {
            for font in [self.body, self.title, self.small, self.icon] {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

struct Window {
    hwnd: HWND,
    parent: HWND,
    fonts: Fonts,
    dpi: u32,
    /// Backgrounds of the static and edit controls: window, card, field.
    brushes: [HBRUSH; 3],
    autostart: bool,
    page: usize,
    /// What is in force: an edit is sent only when it differs from this.
    applied: Values,
}
impl Drop for Window {
    fn drop(&mut self) {
        for brush in self.brushes {
            // SAFETY: our own brushes.
            unsafe {
                DeleteObject(brush);
            }
        }
    }
}
thread_local! {
    static WINDOW_STATE: RefCell<Option<Window>> = const { RefCell::new(None) };
    static REQUESTS: RefCell<VecDeque<Request>> = const { RefCell::new(VecDeque::new()) };
    /// Window procedure of the system button class, before ours.
    static BUTTON_PROC: Cell<isize> = const { Cell::new(0) };
}

const RUN_KEY: windows_sys::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: windows_sys::core::PCWSTR = w!("Galet");
/// The startup value written while the application was called Dynamic Island.
const FORMER_RUN_VALUE: windows_sys::core::PCWSTR = w!("DynamicIsland");

/// Isolated sessions (tests, benches) never read or write the startup entry.
pub(super) fn autostart_allowed() -> bool {
    !cfg!(test) && std::env::var_os("ISLAND_SETTINGS_PATH").is_none()
}
fn autostart_command(executable: &str) -> String {
    format!("\"{executable}\"")
}
pub(super) fn autostart_enabled() -> bool {
    has_run_value(RUN_VALUE)
}
/// Carries a startup entry written under the former name over to this program.
pub(super) fn adopt_former_autostart() {
    if autostart_allowed() && has_run_value(FORMER_RUN_VALUE) && set_autostart(true).is_ok() {
        // SAFETY: removes only our own former value, after the new one is written.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, FORMER_RUN_VALUE) };
    }
}
fn has_run_value(name: windows_sys::core::PCWSTR) -> bool {
    // SAFETY: existence query only, no buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == ERROR_SUCCESS
    }
}
/// Writes or removes this user's single startup value. Only after an explicit save.
pub(super) fn set_autostart(enabled: bool) -> io::Result<()> {
    if !autostart_allowed() {
        return Err(io::Error::other("Démarrage automatique indisponible ici"));
    }
    let status = if enabled {
        let executable = std::env::current_exe()?;
        let executable = executable
            .to_str()
            .ok_or_else(|| io::Error::other("Chemin du programme non pris en charge"))?;
        let value = wide(&autostart_command(executable));
        // SAFETY: NUL-terminated REG_SZ with its exact byte length.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        }
    } else {
        // SAFETY: removes only our own value.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) }
    };
    if status == ERROR_SUCCESS || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
/// GDI wants blue first.
fn bgr(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | (rgb & 0xff00) | (rgb >> 16 & 0xff)
}
pub(super) fn window() -> HWND {
    WINDOW_STATE.with(|s| s.borrow().as_ref().map_or(null_mut(), |s| s.hwnd))
}
pub(super) fn take() -> Option<Request> {
    REQUESTS.with(|s| s.borrow_mut().pop_front())
}
pub(super) fn close() {
    let hwnd = window();
    if !hwnd.is_null() {
        // SAFETY: our own window on this thread.
        unsafe {
            DestroyWindow(hwnd);
        }
    }
    REQUESTS.with(|s| s.borrow_mut().clear());
}
pub(super) fn route(message: &MSG) -> bool {
    let hwnd = window();
    // SAFETY: standard dialog keyboard handling for our own controls.
    !hwnd.is_null() && unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
pub(super) fn status(text: &str) {
    let hwnd = window();
    if !hwnd.is_null() {
        let text = wide(text);
        // SAFETY: our own static control, repainted over its own background.
        unsafe {
            SetWindowTextW(GetDlgItem(hwnd, STATUS), text.as_ptr());
        }
    }
}
/// Shows what is really in force, after a change was applied or refused.
pub(super) fn sync(values: &Values) {
    let hwnd = window();
    if hwnd.is_null() {
        return;
    }
    WINDOW_STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.applied = values.clone();
            state.autostart = values.autostart.is_some();
        }
    });
    // SAFETY: our own controls.
    unsafe { fill(hwnd, values) }
}

fn scaled(value: i32, dpi: u32) -> i32 {
    (f64::from(value) * f64::from(dpi) / 96.0).round() as i32
}

/// How a control is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// A whole row of a card: label on the left, switch on the right.
    Switch {
        first: bool,
        last: bool,
        chip: Option<usize>,
    },
    Segment {
        first: bool,
        last: bool,
    },
    Dot(u32),
    Tab(usize),
    Button {
        destructive: bool,
    },
    /// Accent text at the end of a card row.
    Link,
    /// Row label of a card, beside a field or a segmented control.
    Label,
    Title,
    Caption,
    Status,
    Edit,
}
struct Control {
    text: String,
    id: i32,
    rect: [i32; 4],
    /// None: visible on every page.
    page: Option<usize>,
    look: Look,
    /// Extra window style.
    style: u32,
}
impl Control {
    fn class(&self) -> &'static str {
        match self.look {
            Look::Label | Look::Title | Look::Caption | Look::Status => "STATIC",
            Look::Edit => "EDIT",
            _ => "BUTTON",
        }
    }
}

fn row_top(card: i32, row: i32) -> i32 {
    card + row * CARD.2
}

/// Appends one control: text, identifier, rectangle, page, look and window style.
type AddControl<'a> = dyn FnMut(&str, i32, [i32; 4], Option<usize>, Look, u32) + 'a;

fn controls() -> Vec<Control> {
    let (left, width, height) = CARD;
    let mut list: Vec<Control> = Vec::new();
    let mut add = |text: &str, id: i32, rect: [i32; 4], page: Option<usize>, look, style| {
        list.push(Control {
            text: text.into(),
            id,
            rect,
            page,
            look,
            style,
        });
    };
    let check = WS_TABSTOP | WS_GROUP | BS_AUTOCHECKBOX as u32;
    // Radio buttons of one group: only the first one starts it.
    let radio = |index: usize| {
        BS_AUTORADIOBUTTON as u32 | if index == 0 { WS_GROUP | WS_TABSTOP } else { 0 }
    };
    let push = WS_TABSTOP | WS_GROUP | BS_PUSHBUTTON as u32;

    for (index, (name, ..)) in PAGES.into_iter().enumerate() {
        let rect = [10, 16 + index as i32 * 36, SIDEBAR - 20, 32];
        add(
            name,
            TAB + index as i32,
            rect,
            None,
            Look::Tab(index),
            radio(index),
        );
    }
    for (index, (name, ..)) in PAGES.into_iter().enumerate() {
        let title = [left + 4, 18, width, 32];
        add(name, LABEL, title, Some(index), Look::Title, WS_GROUP);
    }
    let status = [left + 4, 524, width - 8, 22];
    add("", STATUS, status, None, Look::Status, WS_GROUP);

    // Général
    // A row without switch (identifier LABEL) is filled by other controls afterwards.
    let switches = |card: i32, rows: &[(&str, i32)], page: usize, add: &mut AddControl| {
        for (row, &(text, id)) in rows.iter().enumerate() {
            let look = Look::Switch {
                first: row == 0,
                last: row + 1 == rows.len(),
                chip: None,
            };
            let rect = [left, row_top(card, row as i32), width, height];
            if id != LABEL {
                add(text, id, rect, Some(page), look, check);
            }
        }
    };
    switches(
        64,
        &[
            ("Ouvrir au survol", HOVER_OPEN),
            ("Heure et musique quand l'encoche est repliée", COMPACT_INFO),
            ("Musique en grand si je m'absente", AMBIENT),
            ("", LABEL),
            ("Alertes et notification du minuteur", ALERTS),
            ("Lancer avec Windows", AUTOSTART),
        ],
        0,
        &mut add,
    );
    let y = row_top(64, 3);
    add(
        "Musique sur l'écran verrouillé",
        LABEL,
        [left + 16, y + 12, 260, 20],
        Some(0),
        Look::Label,
        WS_GROUP,
    );
    for (index, text) in ["Petit", "Grand"].into_iter().enumerate() {
        let rect = [left + width - 154 + index as i32 * 70, y + 8, 70, 26];
        let look = Look::Segment {
            first: index == 0,
            last: index == 1,
        };
        add(
            text,
            LOCK_SIZE + index as i32,
            rect,
            Some(0),
            look,
            radio(index),
        );
    }
    add(
        "Cliquer à travers l'encoche repliée",
        CLICK_THROUGH,
        [left, row_top(328, 0), width, height],
        Some(0),
        Look::Switch {
            first: true,
            last: false,
            chip: None,
        },
        check,
    );
    let y = row_top(328, 1);
    add(
        "Ouvrir ou masquer",
        LABEL,
        [left + 16, y + 12, 220, 20],
        Some(0),
        Look::Label,
        WS_GROUP,
    );
    add(
        "",
        HOTKEY,
        [left + width - 148, y + 12, 128, 19],
        Some(0),
        Look::Edit,
        WS_TABSTOP | WS_GROUP | ES_AUTOHSCROLL as u32,
    );
    let hint = "Raccourci clavier, par exemple Ctrl+Alt+I. Vide : aucun.";
    add(
        hint,
        LABEL,
        [left + 16, 418, width - 20, 18],
        Some(0),
        Look::Caption,
        WS_GROUP,
    );
    let button = Look::Button { destructive: false };
    add(
        "Recentrer l'encoche",
        RECENTER,
        [left, 450, 176, 32],
        Some(0),
        button,
        push,
    );
    let reset = Look::Button { destructive: true };
    add(
        "Réinitialiser les réglages…",
        RESET,
        [left + 188, 450, 228, 32],
        Some(0),
        reset,
        push,
    );

    // Apparence
    for (row, text) in ["Taille", "Accent", "Animations"].into_iter().enumerate() {
        let rect = [left + 16, row_top(64, row as i32) + 12, 120, 20];
        add(text, LABEL, rect, Some(1), Look::Label, WS_GROUP);
    }
    let segment = |index: usize, count: usize| Look::Segment {
        first: index == 0,
        last: index + 1 == count,
    };
    for (index, zoom) in ZOOMS.into_iter().enumerate() {
        let rect = [left + width - 248 + index as i32 * 58, 72, 58, 26];
        let look = segment(index, ZOOMS.len());
        add(
            &format!("{zoom} %"),
            ZOOM + index as i32,
            rect,
            Some(1),
            look,
            radio(index),
        );
    }
    for (index, accent) in Accent::ALL.into_iter().enumerate() {
        let rect = [
            left + width - 176 + index as i32 * 32,
            row_top(64, 1) + 7,
            28,
            28,
        ];
        let look = Look::Dot(accent.color());
        add(
            accent.label(),
            ACCENT + index as i32,
            rect,
            Some(1),
            look,
            radio(index),
        );
    }
    for (index, motion) in Motion::ALL.into_iter().enumerate() {
        let rect = [
            left + width - 292 + index as i32 * 92,
            row_top(64, 2) + 8,
            92,
            26,
        ];
        let look = segment(index, Motion::ALL.len());
        add(
            motion.label(),
            MOTION + index as i32,
            rect,
            Some(1),
            look,
            radio(index),
        );
    }

    // Modules
    for (index, (.., text)) in nav::TILES.into_iter().enumerate() {
        let look = Look::Switch {
            first: index == 0,
            last: index + 1 == nav::TILES.len(),
            chip: Some(index),
        };
        let rect = [left, row_top(64, index as i32), width, height];
        add(text, MODULE + index as i32, rect, Some(2), look, check);
    }
    let note = "Désactiver le presse-papiers efface son historique.";
    add(
        note,
        LABEL,
        [left + 16, 324, width - 20, 18],
        Some(2),
        Look::Caption,
        WS_GROUP,
    );

    // Minuteurs
    for (index, text) in ["Minuteur", "Travail", "Pause courte", "Pause longue"]
        .into_iter()
        .enumerate()
    {
        let y = row_top(64, index as i32);
        add(
            text,
            LABEL,
            [left + 16, y + 12, 220, 20],
            Some(3),
            Look::Label,
            WS_GROUP,
        );
        let edit = [left + width - 96, y + 12, 40, 19];
        let style = WS_TABSTOP | WS_GROUP | ES_NUMBER as u32 | ES_RIGHT as u32;
        add(
            "",
            DURATION + index as i32,
            edit,
            Some(3),
            Look::Edit,
            style,
        );
    }
    let note = "De 1 à 240 minutes. Un minuteur en cours garde sa durée.";
    add(
        note,
        LABEL,
        [left + 16, 242, width - 20, 18],
        Some(3),
        Look::Caption,
        WS_GROUP,
    );

    // Confidentialité
    switches(
        64,
        &[("Verrouiller avec Windows Hello", PROTECT), ("", LABEL)],
        4,
        &mut add,
    );
    let y = row_top(64, 1);
    add(
        "Reconnaissance faciale",
        LABEL,
        [left + 16, y + 12, 260, 20],
        Some(4),
        Look::Label,
        WS_GROUP,
    );
    add(
        "Configurer…",
        FACE_SETUP,
        [left + width - 136, y + 7, 128, 28],
        Some(4),
        Look::Link,
        push,
    );
    for (index, text) in [
        "Le contenu reste masqué jusqu'à ce que Windows Hello vous reconnaisse.",
        "Le visage demande une caméra infrarouge ; sinon, code PIN ou empreinte.",
        "Tout reste sur cet ordinateur. Le presse-papiers n'est gardé qu'en mémoire.",
    ]
    .into_iter()
    .enumerate()
    {
        let rect = [left + 16, 156 + index as i32 * 22, width - 20, 18];
        add(text, LABEL, rect, Some(4), Look::Caption, WS_GROUP);
    }
    add(
        "Vider le presse-papiers",
        CLEAR,
        [left, 232, 200, 32],
        Some(4),
        button,
        push,
    );
    // Static texts are numbered here so that no two controls share an identifier.
    let labels = list.iter_mut().filter(|control| control.id == LABEL);
    for (number, control) in labels.enumerate() {
        control.id = LABEL + number as i32;
    }
    list
}

fn look_of(id: i32) -> Option<(Look, String)> {
    controls()
        .into_iter()
        .find(|control| control.id == id)
        .map(|control| (control.look, control.text))
}

/// Draws one line of text on a surface, vertically centred.
unsafe fn write(surface: &Surface, font: HFONT, text: &str, rect: [i32; 4], rgb: u32, align: u32) {
    let mut area = RECT {
        left: rect[0],
        top: rect[1],
        right: rect[2],
        bottom: rect[3],
    };
    let mut text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: owned DC and buffers; the previous font is restored before returning.
    unsafe {
        let previous = SelectObject(surface.dc(), font);
        SetBkMode(surface.dc(), TRANSPARENT as i32);
        SetTextColor(surface.dc(), bgr(rgb));
        DrawTextW(
            surface.dc(),
            text.as_mut_ptr(),
            text.len() as i32,
            &mut area,
            DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | align,
        );
        SelectObject(surface.dc(), previous);
    }
}

fn fill_rect(surface: &mut Surface, rect: [f64; 4], radius: f64, color: u32) {
    let size = surface.size();
    theme::rounded(surface.raster(), size, rect, radius, color);
}

/// Everything behind the controls: sidebar, cards, separators, field boxes and units.
fn background(
    width: i32,
    height: i32,
    dpi: u32,
    page: usize,
    fonts: &Fonts,
) -> io::Result<Surface> {
    let mut surface = Surface::new(width, height)?;
    surface.raster().fill(0xff00_0000 | WINDOW_BG);
    let s = f64::from(dpi) / 96.0;
    let px = |r: [i32; 4]| r.map(|n| f64::from(n) * s);
    fill_rect(
        &mut surface,
        px([0, 0, SIDEBAR, CLIENT.1 + 40]),
        0.0,
        SIDEBAR_BG,
    );
    let (left, card_width, row) = CARD;
    for &(top, rows) in cards(page) {
        let area = [left, top, left + card_width, top + rows * row];
        fill_rect(&mut surface, px(area), 10.0 * s, CARD_BG);
        for index in 1..rows {
            let y = top + index * row;
            let line = [left + 16, y, left + card_width, y + 1];
            fill_rect(&mut surface, px(line), 0.0, SEPARATOR);
        }
    }
    for control in controls() {
        if control.look == Look::Edit && control.page == Some(page) {
            let [x, y, w, h] = control.rect;
            let box_ = [x - 8, y - 4, x + w + 8, y + h + 3];
            fill_rect(&mut surface, px(box_), 6.0 * s, FIELD_BG);
            if page == 3 {
                let unit = [x + w + 16, y - 2, x + w + 48, y + h + 2];
                // SAFETY: owned surface and font.
                unsafe {
                    write(
                        &surface,
                        fonts.body,
                        "min",
                        unit.map(|n| scaled(n, dpi)),
                        SECONDARY,
                        DT_LEFT,
                    );
                }
            }
        }
    }
    Ok(surface)
}

/// Paints one button-class control in full.
unsafe fn paint_button(hwnd: HWND, target: HDC) {
    // SAFETY: our own control; the surface is blitted before it is released.
    unsafe {
        let Some((look, text)) = look_of(GetDlgCtrlID(hwnd)) else {
            return;
        };
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let (width, height) = (client.right, client.bottom);
        if width <= 0 || height <= 0 {
            return;
        }
        let checked = SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
        let pushed = SendMessageW(hwnd, BM_GETSTATE, 0, 0) as u32 & BST_PUSHED != 0;
        let enabled = IsWindowEnabled(hwnd) != 0;
        let focused = GetFocus() == hwnd
            && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0;
        WINDOW_STATE.with(|cell| {
            let state = cell.borrow();
            let Some(state) = state.as_ref() else {
                return;
            };
            let Ok(mut surface) = Surface::new(width, height) else {
                return;
            };
            let s = f64::from(state.dpi) / 96.0;
            let d = |n: i32| scaled(n, state.dpi);
            let full = [0.0, 0.0, f64::from(width), f64::from(height)];
            let accent = theme::accent();
            let base = match look {
                Look::Tab(_) => SIDEBAR_BG,
                Look::Button { .. } => WINDOW_BG,
                Look::Switch { .. } => WINDOW_BG,
                _ => CARD_BG,
            };
            surface.raster().fill(0xff00_0000 | base);
            // Where the keyboard is: an accent ring around the shape.
            let ring = |surface: &mut Surface, area: [f64; 4], radius: f64, fill: u32| {
                if focused {
                    let size = surface.size();
                    let color = if fill == accent { PRIMARY } else { accent };
                    theme::button(surface.raster(), size, area, radius, color, fill, 2.0 * s);
                } else {
                    fill_rect(surface, area, radius, fill);
                }
            };
            match look {
                Look::Switch { first, last, chip } => {
                    // The row carries its piece of the card, rounded at both ends.
                    let radius = 10.0 * s;
                    let top = if first { 0.0 } else { -radius };
                    let bottom = if last { full[3] } else { full[3] + radius };
                    fill_rect(&mut surface, [0.0, top, full[2], bottom], radius, CARD_BG);
                    if !first {
                        fill_rect(
                            &mut surface,
                            [16.0 * s, 0.0, full[2], s.max(1.0)],
                            0.0,
                            SEPARATOR,
                        );
                    }
                    let mut x = 16;
                    if let Some(module) = chip {
                        let area = [d(16), d(9), d(40), d(33)];
                        fill_rect(
                            &mut surface,
                            area.map(f64::from),
                            6.0 * s,
                            nav::COLORS[module],
                        );
                        write(
                            &surface,
                            state.fonts.icon,
                            nav::ICONS[module],
                            area,
                            PRIMARY,
                            DT_CENTER,
                        );
                        x = 52;
                    }
                    let color = if enabled { PRIMARY } else { SECONDARY };
                    let label = [d(x), 0, width - d(72), height];
                    write(&surface, state.fonts.body, &text, label, color, DT_LEFT);
                    let track = [full[2] - 56.0 * s, 9.0 * s, full[2] - 14.0 * s, 33.0 * s];
                    let mut fill = if checked { accent } else { FIELD_BG };
                    let mut knob = PRIMARY;
                    if !enabled {
                        fill = island_ui::mix(CARD_BG, fill, 0.45);
                        knob = island_ui::mix(CARD_BG, knob, 0.45);
                    }
                    ring(&mut surface, track, 12.0 * s, fill);
                    let x = if checked {
                        track[2] - 22.0 * s
                    } else {
                        track[0] + 2.0 * s
                    };
                    let disc = [x, track[1] + 2.0 * s, x + 20.0 * s, track[3] - 2.0 * s];
                    fill_rect(&mut surface, disc, 10.0 * s, knob);
                }
                Look::Segment { first, last } => {
                    let radius = 8.0 * s;
                    let left = if first { 0.0 } else { -radius };
                    let right = if last { full[2] } else { full[2] + radius };
                    fill_rect(&mut surface, [left, 0.0, right, full[3]], radius, FIELD_BG);
                    let pill = [2.0 * s, 2.0 * s, full[2] - 2.0 * s, full[3] - 2.0 * s];
                    let fill = if checked { 0x636366 } else { FIELD_BG };
                    ring(&mut surface, pill, 6.0 * s, fill);
                    write(
                        &surface,
                        state.fonts.small,
                        &text,
                        [0, 0, width, height],
                        PRIMARY,
                        DT_CENTER,
                    );
                }
                Look::Dot(color) => {
                    if checked || focused {
                        let outer = if focused { accent } else { PRIMARY };
                        fill_rect(&mut surface, full, full[2] / 2.0, outer);
                        let gap = 2.0 * s;
                        let inner = [gap, gap, full[2] - gap, full[3] - gap];
                        fill_rect(&mut surface, inner, full[2] / 2.0 - gap, CARD_BG);
                    }
                    let inset = 5.0 * s;
                    let disc = [inset, inset, full[2] - inset, full[3] - inset];
                    fill_rect(&mut surface, disc, full[2] / 2.0 - inset, color);
                }
                Look::Tab(page) => {
                    let (_, glyph, tint) = PAGES[page];
                    let fill = if checked { accent } else { SIDEBAR_BG };
                    ring(&mut surface, full, 8.0 * s, fill);
                    let chip = [d(8), d(6), d(28), d(26)];
                    fill_rect(&mut surface, chip.map(f64::from), 5.0 * s, tint);
                    write(&surface, state.fonts.icon, glyph, chip, PRIMARY, DT_CENTER);
                    let label = [d(36), 0, width, height];
                    write(&surface, state.fonts.body, &text, label, PRIMARY, DT_LEFT);
                }
                Look::Link => {
                    let fill = if pushed { FIELD_BG } else { CARD_BG };
                    ring(&mut surface, full, 6.0 * s, fill);
                    write(
                        &surface,
                        state.fonts.body,
                        &text,
                        [0, 0, width - d(8), height],
                        accent,
                        DT_RIGHT,
                    );
                }
                Look::Button { destructive } => {
                    let fill = if pushed { 0x545456 } else { FIELD_BG };
                    ring(&mut surface, full, 8.0 * s, fill);
                    let color = if destructive { DESTRUCTIVE } else { PRIMARY };
                    write(
                        &surface,
                        state.fonts.body,
                        &text,
                        [0, 0, width, height],
                        color,
                        DT_CENTER,
                    );
                }
                _ => return,
            }
            GdiFlush();
            BitBlt(target, 0, 0, width, height, surface.dc(), 0, 0, SRCCOPY);
        });
    }
}

/// The system button keeps its state, keyboard and accessibility; only its look is ours.
unsafe extern "system" fn button_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: the stored value is the procedure that SetWindowLongPtrW returned for this class.
    unsafe {
        let original: WNDPROC = std::mem::transmute::<isize, WNDPROC>(BUTTON_PROC.get());
        let forward = |msg, wp, lp| CallWindowProcW(original, hwnd, msg, wp, lp);
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                paint_button(hwnd, dc);
                EndPaint(hwnd, &paint);
                0
            }
            WM_PRINTCLIENT => {
                paint_button(hwnd, wp as HDC);
                0
            }
            BM_SETCHECK | BM_SETSTATE | WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_LBUTTONDOWN
            | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_KEYDOWN | WM_KEYUP | WM_CAPTURECHANGED
            | WM_UPDATEUISTATE => {
                // The classic button draws these at once: clip its drawing to nothing for the
                // duration, then repaint ourselves. Never hide it (WM_SETREDRAW does): an
                // auto radio button walks its visible group and would loop for ever.
                let mut bounds = RECT::default();
                let clipped = GetWindowRgnBox(hwnd, &mut bounds) != RGN_ERROR;
                if !clipped {
                    // The system owns the region from here.
                    SetWindowRgn(hwnd, CreateRectRgn(0, 0, 0, 0), 0);
                }
                let result = forward(msg, wp, lp);
                if !clipped && IsWindow(hwnd) != 0 {
                    SetWindowRgn(hwnd, null_mut(), 0);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                result
            }
            _ => forward(msg, wp, lp),
        }
    }
}

/// Dark title bar in the colour of the window; ignored where Windows does not offer it.
unsafe fn dark_frame(hwnd: HWND) {
    // SAFETY: each attribute receives a value of its documented size.
    unsafe {
        for (attribute, value) in [(20u32, 1u32), (35, bgr(WINDOW_BG))] {
            DwmSetWindowAttribute(hwnd, attribute, (&value as *const u32).cast(), 4);
        }
    }
}

pub(super) fn open(parent: HWND, values: &Values) -> io::Result<()> {
    if window().is_null() {
        create(parent, values, true)
    } else {
        sync(values);
        // SAFETY: brings back our own window.
        unsafe {
            SetForegroundWindow(window());
        }
        Ok(())
    }
}
fn create(parent: HWND, values: &Values, visible: bool) -> io::Result<()> {
    // SAFETY: class, controls and GDI objects are owned by this thread until WM_NCDESTROY.
    unsafe {
        let instance = GetModuleHandleW(null_mut());
        let class = w!("Galet.Settings");
        let descriptor = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
            ),
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&descriptor) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(io::Error::last_os_error());
        }
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class,
            w!("Galet — Réglages"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CLIENT.0,
            CLIENT.1,
            null_mut(), // a normal window: never topmost over other applications
            null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        dark_frame(hwnd);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let px = |v: i32| scaled(v, dpi);
        let fonts = match Fonts::new(dpi) {
            Ok(fonts) => fonts,
            Err(error) => {
                DestroyWindow(hwnd);
                return Err(error);
            }
        };
        let brushes = [WINDOW_BG, CARD_BG, FIELD_BG].map(|color| CreateSolidBrush(bgr(color)));
        let (body, title, small) = (fonts.body, fonts.title, fonts.small);
        WINDOW_STATE.with(|s| {
            *s.borrow_mut() = Some(Window {
                hwnd,
                parent,
                fonts,
                dpi,
                brushes,
                autostart: values.autostart.is_some(),
                page: 0,
                applied: values.clone(),
            })
        });
        for c in controls() {
            let (class, text) = (wide(c.class()), wide(&c.text));
            let shown = if c.page.is_none_or(|page| page == 0) {
                WS_VISIBLE
            } else {
                0
            };
            let control = CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | shown | c.style,
                px(c.rect[0]),
                px(c.rect[1]),
                px(c.rect[2]),
                px(c.rect[3]),
                hwnd,
                c.id as usize as _,
                instance,
                std::ptr::null(),
            );
            if control.is_null() {
                let error = io::Error::last_os_error();
                close();
                return Err(error);
            }
            let font = match c.look {
                Look::Title => title,
                Look::Caption | Look::Status => small,
                _ => body,
            };
            SendMessageW(control, WM_SETFONT, font as usize, 0);
            if c.class() == "BUTTON" {
                let hook = button_proc as unsafe extern "system" fn(_, _, _, _) -> _;
                let previous = SetWindowLongPtrW(control, GWLP_WNDPROC, hook as usize as isize);
                if previous != hook as usize as isize {
                    BUTTON_PROC.set(previous);
                }
            }
        }
        SendMessageW(GetDlgItem(hwnd, TAB), BM_SETCHECK, 1, 0);
        fill(hwnd, values);
        // Focus rings appear with the keyboard, not with the mouse.
        let hide = UIS_SET as usize | (UISF_HIDEFOCUS as usize) << 16;
        SendMessageW(hwnd, WM_CHANGEUISTATE, hide, 0);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: px(CLIENT.0),
            bottom: px(CLIENT.1),
        };
        AdjustWindowRectExForDpi(
            &mut rect,
            style,
            0,
            WS_EX_CONTROLPARENT,
            GetDpiForWindow(hwnd),
        );
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if visible {
            // Not ShowWindow: its first call obeys how the program was launched, so a
            // hidden or minimized start would leave this window invisible.
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(hwnd);
            SetFocus(GetDlgItem(hwnd, TAB));
        }
    }
    Ok(())
}

fn show_page(hwnd: HWND, page: usize) {
    WINDOW_STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.page = page;
        }
    });
    // SAFETY: our own window and controls.
    unsafe {
        for c in controls() {
            if let Some(own) = c.page {
                ShowWindow(
                    GetDlgItem(hwnd, c.id),
                    if own == page { SW_SHOWNA } else { SW_HIDE },
                );
            }
        }
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

/// Moving to a screen with another scale: new fonts, same layout in logical units.
unsafe fn rescale(hwnd: HWND, dpi: u32, suggested: &RECT) {
    // SAFETY: our own window and controls; old fonts are released after replacement.
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let Ok(fonts) = Fonts::new(dpi) else {
            return;
        };
        let (body, title, small) = (fonts.body, fonts.title, fonts.small);
        let old = WINDOW_STATE.with(|s| {
            s.borrow_mut().as_mut().map(|s| {
                s.dpi = dpi;
                std::mem::replace(&mut s.fonts, fonts)
            })
        });
        for c in controls() {
            let control = GetDlgItem(hwnd, c.id);
            SetWindowPos(
                control,
                null_mut(),
                scaled(c.rect[0], dpi),
                scaled(c.rect[1], dpi),
                scaled(c.rect[2], dpi),
                scaled(c.rect[3], dpi),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let font = match c.look {
                Look::Title => title,
                Look::Caption | Look::Status => small,
                _ => body,
            };
            SendMessageW(control, WM_SETFONT, font as usize, 0);
        }
        drop(old);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

unsafe fn fill(hwnd: HWND, values: &Values) {
    // SAFETY: all identifiers belong to controls of this window.
    unsafe {
        let checked = |id: i32, on: bool| {
            let control = GetDlgItem(hwnd, id);
            if (SendMessageW(control, BM_GETCHECK, 0, 0) == BST_CHECKED as isize) != on {
                SendMessageW(control, BM_SETCHECK, usize::from(on), 0);
            }
        };
        let look = values.appearance;
        for (index, zoom) in ZOOMS.into_iter().enumerate() {
            checked(ZOOM + index as i32, zoom == look.zoom);
        }
        for (index, accent) in Accent::ALL.into_iter().enumerate() {
            checked(ACCENT + index as i32, accent == look.accent);
        }
        for (index, motion) in Motion::ALL.into_iter().enumerate() {
            checked(MOTION + index as i32, motion == look.motion);
        }
        checked(ALERTS, look.alerts);
        checked(HOVER_OPEN, look.hover_open);
        checked(CLICK_THROUGH, look.click_through);
        // Passing clicks, resting on the island always opens it.
        EnableWindow(GetDlgItem(hwnd, HOVER_OPEN), i32::from(!look.click_through));
        checked(COMPACT_INFO, look.compact_info);
        checked(AMBIENT, look.ambient);
        checked(LOCK_SIZE, !look.lock_cover);
        checked(LOCK_SIZE + 1, look.lock_cover);
        checked(PROTECT, look.protect);
        for (index, on) in values.modules.into_iter().enumerate() {
            checked(MODULE + index as i32, on);
        }
        checked(AUTOSTART, values.autostart == Some(true));
        EnableWindow(
            GetDlgItem(hwnd, AUTOSTART),
            i32::from(values.autostart.is_some()),
        );
        let text = |id: i32, value: &str| {
            if field(hwnd, id) != value {
                SetWindowTextW(GetDlgItem(hwnd, id), wide(value).as_ptr());
            }
        };
        let t = values.timer;
        for (index, minutes) in [t.minutes, t.work, t.short_break, t.long_break]
            .into_iter()
            .enumerate()
        {
            let id = DURATION + index as i32;
            SendMessageW(GetDlgItem(hwnd, id), EM_SETLIMITTEXT, 3, 0);
            text(id, &minutes.to_string());
        }
        SendMessageW(GetDlgItem(hwnd, HOTKEY), EM_SETLIMITTEXT, 32, 0);
        text(HOTKEY, &values.shortcut);
        // Accent colours change the switches and the sidebar too.
        RedrawWindow(
            hwnd,
            std::ptr::null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }
}

fn field(hwnd: HWND, id: i32) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: bounded read of our own control.
    let count = unsafe {
        GetWindowTextW(
            GetDlgItem(hwnd, id),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
        .trim()
        .to_string()
}

/// What the controls say. An invalid field keeps the value in force and reports why.
fn read(hwnd: HWND, base: &Values, autostart: bool) -> (Values, Option<&'static str>) {
    let mut error = None;
    // SAFETY: reads the state of our own buttons.
    let checked = |id: i32| unsafe {
        SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize
    };
    let chosen = |first: i32, count: usize| (0..count).find(|i| checked(first + *i as i32));
    let mut values = base.clone();
    let t = base.timer;
    let mut minutes = [t.minutes, t.work, t.short_break, t.long_break];
    for (index, value) in minutes.iter_mut().enumerate() {
        match field(hwnd, DURATION + index as i32)
            .parse()
            .ok()
            .filter(|n| (1..=240).contains(n))
        {
            Some(typed) => *value = typed,
            None => error = Some("Chaque durée doit être comprise entre 1 et 240 minutes."),
        }
    }
    values.timer = Config {
        minutes: minutes[0],
        work: minutes[1],
        short_break: minutes[2],
        long_break: minutes[3],
    };
    let shortcut = field(hwnd, HOTKEY);
    let shortcut = if shortcut == "none" {
        String::new()
    } else {
        shortcut
    };
    match preferences::hotkey(&shortcut) {
        Ok(_) => values.shortcut = shortcut,
        Err(problem) => error = Some(problem),
    }
    let look = base.appearance;
    values.appearance = Appearance {
        zoom: chosen(ZOOM, ZOOMS.len()).map_or(look.zoom, |i| ZOOMS[i]),
        accent: chosen(ACCENT, Accent::ALL.len()).map_or(look.accent, |i| Accent::ALL[i]),
        motion: chosen(MOTION, Motion::ALL.len()).map_or(look.motion, |i| Motion::ALL[i]),
        alerts: checked(ALERTS),
        hover_open: checked(HOVER_OPEN),
        click_through: checked(CLICK_THROUGH),
        compact_info: checked(COMPACT_INFO),
        ambient: checked(AMBIENT),
        lock_cover: chosen(LOCK_SIZE, 2).map_or(look.lock_cover, |i| i == 1),
        protect: checked(PROTECT),
    };
    for (index, on) in values.modules.iter_mut().enumerate() {
        *on = checked(MODULE + index as i32);
    }
    values.autostart = autostart.then(|| checked(AUTOSTART));
    (values, error)
}

fn post(request: Request) {
    let parent = WINDOW_STATE.with(|s| s.borrow().as_ref().map(|s| s.parent));
    if let Some(parent) = parent {
        REQUESTS.with(|s| s.borrow_mut().push_back(request));
        // SAFETY: payload-free notification; the request stays on this thread.
        unsafe {
            PostMessageW(parent, SUBMIT, 0, 0);
        }
    }
}

/// Applies the controls at once, if they say something new.
fn commit(hwnd: HWND) {
    let state = WINDOW_STATE.with(|s| {
        s.borrow()
            .as_ref()
            .map(|s| (s.applied.clone(), s.autostart))
    });
    let Some((applied, autostart)) = state else {
        return;
    };
    let (values, error) = read(hwnd, &applied, autostart);
    status(error.unwrap_or(""));
    if values != applied {
        WINDOW_STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.applied = values.clone();
            }
        });
        post(Request::Save(values));
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: only our own window and controls; no pointer crosses to another thread.
    unsafe {
        match msg {
            WM_CLOSE => {
                commit(hwnd); // a field being typed in is not lost
                DestroyWindow(hwnd);
                return 0;
            }
            WM_NCDESTROY => {
                drop(WINDOW_STATE.with(|s| s.borrow_mut().take()));
            }
            WM_ACTIVATE if wp as u16 != WA_INACTIVE as u16 => post(Request::Refresh),
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let id = GetDlgCtrlID(lp as HWND);
                let look = look_of(id).map(|(look, _)| look);
                let (text, background, brush) = match look {
                    Some(Look::Edit) => (PRIMARY, FIELD_BG, 2),
                    Some(Look::Label) => (PRIMARY, CARD_BG, 1),
                    Some(Look::Title) => (PRIMARY, WINDOW_BG, 0),
                    _ => (SECONDARY, WINDOW_BG, 0),
                };
                // The captions under the Hello switch sit on the window, not on a card.
                SetTextColor(wp as _, bgr(text));
                SetBkColor(wp as _, bgr(background));
                return WINDOW_STATE
                    .with(|s| s.borrow().as_ref().map_or(0, |s| s.brushes[brush] as isize));
            }
            WM_DPICHANGED => {
                rescale(hwnd, u32::from(wp as u16), &*(lp as *const RECT));
                return 0;
            }
            WM_ERASEBKGND => {
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                WINDOW_STATE.with(|cell| {
                    if let Some(state) = cell.borrow().as_ref()
                        && let Ok(surface) = background(
                            client.right,
                            client.bottom,
                            state.dpi,
                            state.page,
                            &state.fonts,
                        )
                    {
                        GdiFlush();
                        BitBlt(
                            wp as HDC,
                            0,
                            0,
                            client.right,
                            client.bottom,
                            surface.dc(),
                            0,
                            0,
                            SRCCOPY,
                        );
                    }
                });
                return 1;
            }
            WM_COMMAND => {
                let id = wp as u16 as i32;
                let code = (wp >> 16) as u32;
                if code == EN_KILLFOCUS && (DURATION..=HOTKEY).contains(&id) {
                    commit(hwnd);
                } else if code == BN_CLICKED {
                    match id {
                        IDOK => commit(hwnd), // Enter
                        IDCANCEL => {
                            SendMessageW(hwnd, WM_CLOSE, 0, 0); // Escape
                        }
                        CLEAR => post(Request::ClearHistory),
                        RECENTER => post(Request::Recenter),
                        FACE_SETUP => post(Request::FaceSetup),
                        RESET => {
                            if MessageBoxW(
                                hwnd,
                                w!(
                                    "Remettre tous les réglages par défaut, raccourcis clavier compris ?\n\nLe presse-papiers sera désactivé et vidé. Vos raccourcis, vos références de fichiers et le démarrage avec Windows ne changent pas."
                                ),
                                w!("Réinitialiser"),
                                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                            ) == IDYES
                            {
                                post(Request::Reset);
                            }
                        }
                        _ if (TAB..TAB + PAGES.len() as i32).contains(&id) => {
                            show_page(hwnd, (id - TAB) as usize);
                        }
                        _ if look_of(id).is_some_and(|(look, _)| {
                            matches!(
                                look,
                                Look::Switch { .. } | Look::Segment { .. } | Look::Dot(_)
                            )
                        }) =>
                        {
                            commit(hwnd)
                        }
                        _ => {}
                    }
                }
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values {
            appearance: Appearance {
                zoom: 115,
                accent: Accent::Violet,
                motion: Motion::Fast,
                alerts: false,
                hover_open: false,
                click_through: false,
                compact_info: true,
                ambient: false,
                lock_cover: false,
                protect: true,
            },
            modules: [true, false, true, false, false, true],
            timer: Config {
                minutes: 10,
                work: 50,
                short_break: 8,
                long_break: 20,
            },
            shortcut: "Ctrl+Alt+I".into(),
            autostart: None,
        }
    }

    /// What the window draws, for a visual check of each page.
    unsafe fn preview(hwnd: HWND, page: usize) {
        let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR") else {
            return;
        };
        // SAFETY: hidden owned window; every control prints into our own bitmap.
        unsafe {
            let dpi = WINDOW_STATE.with(|s| s.borrow().as_ref().unwrap().dpi);
            let (width, height) = (scaled(CLIENT.0, dpi), scaled(CLIENT.1, dpi));
            let surface = WINDOW_STATE.with(|s| {
                let state = s.borrow();
                let fonts = &state.as_ref().unwrap().fonts;
                background(width, height, dpi, page, fonts).unwrap()
            });
            for c in controls() {
                if c.page.is_some_and(|own| own != page) {
                    continue;
                }
                let control = GetDlgItem(hwnd, c.id);
                let [x, y, ..] = c.rect;
                SetViewportOrgEx(surface.dc(), scaled(x, dpi), scaled(y, dpi), null_mut());
                let flags = PRF_CLIENT | PRF_ERASEBKGND;
                SendMessageW(control, WM_PRINT, surface.dc() as usize, flags as isize);
                SetViewportOrgEx(surface.dc(), 0, 0, null_mut());
            }
            let mut surface = surface;
            for pixel in surface.raster() {
                *pixel |= 0xff00_0000;
            }
            surface
                .save_preview(
                    &std::path::PathBuf::from(dir).join(format!("settings-{page}.bmp")),
                    WINDOW_BG,
                )
                .unwrap();
        }
    }

    #[test]
    fn hidden_window_applies_each_change_and_releases_resources() {
        // Activating the window also asks for a refresh: not what these checks are about.
        let next = || std::iter::from_fn(take).find(|request| *request != Request::Refresh);
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        assert!(!autostart_allowed(), "tests never touch the startup entry");
        assert!(set_autostart(true).is_err());
        assert_eq!(autostart_command(r"C:\A b\x.exe"), "\"C:\\A b\\x.exe\"");
        let values = values();
        let resources = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
        create(null_mut(), &values, false).unwrap();
        close();
        let before = resources();
        for round in 0..10 {
            create(null_mut(), &values, false).unwrap();
            let hwnd = window();
            let mut ids: Vec<i32> = controls().iter().map(|c| c.id).collect();
            let total = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), total, "every control has its own identifier");
            // SAFETY: hidden owned window and its controls.
            unsafe {
                assert_eq!(
                    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
                    0
                );
                assert_eq!(IsWindowEnabled(GetDlgItem(hwnd, AUTOSTART)), 0);
                let click = |id: i32| {
                    SendMessageW(hwnd, WM_COMMAND, id as usize, 0);
                };
                let toggle = |id: i32, on: bool| {
                    SendMessageW(GetDlgItem(hwnd, id), BM_SETCHECK, usize::from(on), 0);
                    click(id);
                };
                let type_in = |id: i32, text: &str| {
                    SetWindowTextW(GetDlgItem(hwnd, id), wide(text).as_ptr());
                    click(IDOK);
                };
                // Nothing changed: nothing is sent.
                click(IDOK);
                assert!(next().is_none());
                // A switch applies at once.
                toggle(HOVER_OPEN, true);
                let mut expected = values.clone();
                expected.appearance.hover_open = true;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                // Invalid fields send nothing and keep the value in force.
                for (id, bad, good) in [(DURATION, "0", "10"), (HOTKEY, "Win+D", "Ctrl+Alt+I")] {
                    type_in(id, bad);
                    assert!(next().is_none(), "{bad}");
                    assert!(!field(hwnd, STATUS).is_empty());
                    type_in(id, good);
                    assert!(next().is_none());
                }
                // Real clicks: a radio button walks its group while being clicked.
                let press = |id: i32| {
                    let control = GetDlgItem(hwnd, id);
                    SendMessageW(control, WM_LBUTTONDOWN, 1, 0x0005_0005);
                    SendMessageW(control, WM_LBUTTONUP, 0, 0x0005_0005);
                };
                let pressed = |id: i32| {
                    SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize
                };
                press(TAB + 2);
                assert!(pressed(TAB + 2) && !pressed(TAB));
                press(MODULE + 3);
                expected.modules[3] = true;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                press(TAB + 1);
                press(ZOOM + 1);
                expected.appearance.zoom = 100;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                assert!(pressed(ZOOM + 1) && !pressed(ZOOM + 2));
                press(TAB);
                assert!(next().is_none());
                press(LOCK_SIZE + 1);
                expected.appearance.lock_cover = true;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                press(LOCK_SIZE);
                expected.appearance.lock_cover = false;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                type_in(DURATION, "12");
                expected.timer.minutes = 12;
                assert_eq!(next(), Some(Request::Save(expected.clone())));
                click(CLEAR);
                click(RECENTER);
                click(FACE_SETUP);
                assert_eq!(next(), Some(Request::ClearHistory));
                assert_eq!(next(), Some(Request::Recenter));
                assert_eq!(next(), Some(Request::FaceSetup));
                // The window shows what the application really kept.
                sync(&values);
                assert_eq!(field(hwnd, DURATION), "10");
                assert_eq!(
                    SendMessageW(GetDlgItem(hwnd, HOVER_OPEN), BM_GETCHECK, 0, 0),
                    0
                );
                assert!(next().is_none());
                // Only the controls of the chosen page stay.
                let shown = |id: i32| {
                    GetWindowLongW(GetDlgItem(hwnd, id), GWL_STYLE) as u32 & WS_VISIBLE != 0
                };
                assert!(shown(HOVER_OPEN) && !shown(MODULE));
                for page in 0..PAGES.len() {
                    show_page(hwnd, page);
                    for index in 0..PAGES.len() {
                        SendMessageW(
                            GetDlgItem(hwnd, TAB + index as i32),
                            BM_SETCHECK,
                            usize::from(index == page),
                            0,
                        );
                    }
                    if round == 0 {
                        preview(hwnd, page);
                    } else {
                        // Painting every control must not leak.
                        let dc = CreateCompatibleDC(null_mut());
                        for c in controls().iter().filter(|c| c.class() == "BUTTON") {
                            paint_button(GetDlgItem(hwnd, c.id), dc);
                        }
                        DeleteDC(dc);
                    }
                }
                assert!(shown(PROTECT) && !shown(HOVER_OPEN));
                let suggested = RECT {
                    left: 0,
                    top: 0,
                    right: 1440,
                    bottom: 1040,
                };
                SendMessageW(
                    hwnd,
                    WM_DPICHANGED,
                    192 | (192 << 16),
                    &suggested as *const RECT as isize,
                );
                let mut rect = RECT::default();
                GetClientRect(GetDlgItem(hwnd, CLEAR), &mut rect);
                assert_eq!((rect.right, rect.bottom), (400, 64));
                assert_eq!(WINDOW_STATE.with(|s| s.borrow().as_ref().unwrap().dpi), 192);
            }
            close();
            assert!(window().is_null());
        }
        assert_eq!(resources(), before);
    }
}
