use crate::{TextRect, theme};
use island_core::modules::{ModuleId, Modules, Page};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Home,
    /// Module tab of the top bar, in TILES order.
    Tab(u8),
    OpenMedia,
    OpenTimer,
    OpenLauncher,
    OpenSystem,
    OpenClipboard,
    OpenFiles,
    ToggleMedia,
    ToggleTimer,
    ToggleLauncher,
    ToggleSystem,
    ToggleClipboard,
    ToggleFiles,
    Preferences,
    Countdown,
    Pomodoro,
    TimerPrimary,
    TimerReset,
    TimerSettings,
    AddShortcut,
    FavoriteFilter,
    PreviousShortcuts,
    NextShortcuts,
    Launch(u8),
    Pin(u8),
    EditShortcut(u8),
    SystemMeasures,
    ClipboardClear,
    ClipboardCopy(u8),
    ClipboardRemove(u8),
    FilesAdd,
    FilesOpen(u8),
    FilesReveal(u8),
    FilesRemove(u8),
    /// The only control of a protected page.
    Unlock,
    PreviousItems,
    NextItems,
}
#[derive(Default)]
pub struct Feedback {
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub focus: Option<Action>,
    /// Filled rows of the clipboard or files page; empty rows have no control.
    pub items: u8,
    /// The visible page is protected: its content controls do not exist.
    pub locked: bool,
    /// The list has more entries than its rows: only then are the page arrows shown.
    pub paged: bool,
}
/// Row of a list control, if this action is one.
pub fn row_of(a: Action) -> Option<u8> {
    match a {
        Action::ClipboardCopy(row)
        | Action::ClipboardRemove(row)
        | Action::FilesOpen(row)
        | Action::FilesReveal(row)
        | Action::FilesRemove(row) => Some(row),
        _ => None,
    }
}

/// Rows of the clipboard and files pages.
pub const ITEM_ROWS: u8 = 4;

/// One line per tile, in the same order: what opening it gives.
pub const HINTS: [&str; 6] = [
    "Musique et vidéos",
    "Minuteur, Pomodoro",
    "Applis et dossiers",
    "Processeur, réseau",
    "Textes copiés",
    "Sous la main",
];
/// Glyphs of the Windows icon font and one colour per module, in the same order.
pub const ICONS: [&str; 6] = [
    "\u{E8D6}", "\u{E916}", "\u{E71D}", "\u{E9D9}", "\u{E77F}", "\u{E8B7}",
];
pub const COLORS: [u32; 6] = [0xff375f, 0xff9f0a, 0x0a84ff, 0x30d158, 0xbf5af2, 0x32ade6];
/// Grey track behind the two timer modes.
pub const SEGMENTS: [f64; 4] = [22.0, 40.0, 232.0, 70.0];
/// Catalogue position of the module shown by a page.
pub fn page_index(page: Page) -> Option<usize> {
    match page {
        Page::Home => None,
        Page::Media => Some(0),
        Page::Timer => Some(1),
        Page::Launcher => Some(2),
        Page::System => Some(3),
        Page::Clipboard => Some(4),
        Page::Files => Some(5),
    }
}
/// The bar at the top of the open island: home, one tab per module, settings.
pub const TABS: [Action; 8] = [
    Action::Home,
    Action::Tab(0),
    Action::Tab(1),
    Action::Tab(2),
    Action::Tab(3),
    Action::Tab(4),
    Action::Tab(5),
    Action::Preferences,
];
/// Where the bar names the tab under the pointer or the keyboard, else the open page.
pub const TAB_NAME: [f64; 4] = [238.0, 10.0, 330.0, 30.0];
/// Name of a tab of the bar; other controls have none.
pub fn tab_name(a: Action) -> Option<&'static str> {
    match a {
        Action::Home => Some("Accueil"),
        Action::Preferences => Some("Réglages"),
        Action::Tab(i) => TILES.get(usize::from(i)).map(|tile| tile.3),
        _ => None,
    }
}
/// The tab of the open page.
pub fn current_tab(page: Page) -> Action {
    page_index(page).map_or(Action::Home, |index| Action::Tab(index as u8))
}
/// What a module tab opens: the same command as its home tile.
pub fn open_of(a: Action) -> Action {
    match a {
        Action::Tab(i) => TILES.get(usize::from(i)).map_or(a, |tile| tile.1),
        other => other,
    }
}
/// The page beside the open one in the bar, among those already turned on. It never
/// turns a module on and stops at both ends.
pub fn neighbour(modules: Modules, step: i32) -> Option<Action> {
    let usable: Vec<Action> = std::iter::once(Action::Home)
        .chain(
            TILES
                .iter()
                .filter(|tile| modules.enabled(tile.0))
                .map(|tile| tile.1),
        )
        .collect();
    let current = open_of(current_tab(modules.page));
    let at = usable.iter().position(|a| *a == current)?;
    usable.get(at.checked_add_signed(step as isize)?).copied()
}

/// Home tiles, in reading order: two columns, three rows.
pub const TILES: [(ModuleId, Action, Action, &str); 6] = [
    (
        ModuleId::Media,
        Action::OpenMedia,
        Action::ToggleMedia,
        "Multimédia",
    ),
    (
        ModuleId::Timer,
        Action::OpenTimer,
        Action::ToggleTimer,
        "Minuteurs",
    ),
    (
        ModuleId::Launcher,
        Action::OpenLauncher,
        Action::ToggleLauncher,
        "Raccourcis",
    ),
    (
        ModuleId::System,
        Action::OpenSystem,
        Action::ToggleSystem,
        "Système",
    ),
    (
        ModuleId::Clipboard,
        Action::OpenClipboard,
        Action::ToggleClipboard,
        "Presse-papiers",
    ),
    (
        ModuleId::Files,
        Action::OpenFiles,
        Action::ToggleFiles,
        "Fichiers",
    ),
];
fn tile(index: usize) -> [f64; 4] {
    let x = 16.0 + (index % 2) as f64 * 180.0;
    let y = 40.0 + (index / 2) as f64 * 41.0;
    [x, y, x + 172.0, y + 38.0]
}
/// Slot of the top bar, from the left.
fn tab(slot: u8) -> [f64; 4] {
    let x = 18.0 + f64::from(slot) * 31.0;
    [x, 7.0, x + 31.0, 33.0]
}
fn item(row: u8, left: f64, right: f64) -> [f64; 4] {
    let y = 68.0 + f64::from(row.min(ITEM_ROWS - 1)) * 23.0;
    [left, y, right, y + 21.0]
}
fn shortcut(row: u8, left: f64, right: f64) -> [f64; 4] {
    let y = 84.0 + f64::from(row.min(2)) * 24.0;
    [left, y, right, y + 21.0]
}

pub fn rect(a: Action) -> [f64; 4] {
    if let Some(index) = TILES.iter().position(|(_, open, _, _)| *open == a) {
        return tile(index);
    }
    match a {
        Action::Home => tab(0),
        Action::Tab(i) => tab(i.min(5) + 1),
        Action::Preferences => [334.0, 7.0, 365.0, 33.0],
        Action::Countdown => [24.0, 42.0, 116.0, 68.0],
        Action::Pomodoro => [122.0, 42.0, 230.0, 68.0],
        Action::TimerPrimary => [24.0, 123.0, 148.0, 151.0],
        Action::TimerReset => [156.0, 123.0, 260.0, 151.0],
        Action::TimerSettings => [268.0, 123.0, 360.0, 151.0],
        Action::AddShortcut => [24.0, 55.0, 110.0, 78.0],
        Action::FavoriteFilter => [118.0, 55.0, 232.0, 78.0],
        Action::PreviousShortcuts => [270.0, 55.0, 310.0, 78.0],
        Action::NextShortcuts => [318.0, 55.0, 360.0, 78.0],
        Action::Launch(row) => shortcut(row, 24.0, 264.0),
        Action::Pin(row) => shortcut(row, 272.0, 310.0),
        Action::EditShortcut(row) => shortcut(row, 318.0, 360.0),
        Action::SystemMeasures => [262.0, 138.0, 360.0, 163.0],
        Action::ClipboardClear | Action::FilesAdd => [268.0, 40.0, 360.0, 63.0],
        Action::PreviousItems => [184.0, 40.0, 222.0, 63.0],
        Action::NextItems => [226.0, 40.0, 264.0, 63.0],
        Action::ClipboardCopy(row) => item(row, 24.0, 314.0),
        Action::ClipboardRemove(row) | Action::FilesRemove(row) => item(row, 320.0, 360.0),
        Action::FilesOpen(row) => item(row, 24.0, 264.0),
        Action::FilesReveal(row) => item(row, 270.0, 314.0),
        Action::Unlock => [132.0, 118.0, 252.0, 146.0],
        // Home tiles are resolved above; modules are switched off from the settings
        // window or the tray menu, which have no rectangle here.
        Action::OpenMedia
        | Action::OpenTimer
        | Action::OpenLauncher
        | Action::OpenSystem
        | Action::OpenClipboard
        | Action::OpenFiles
        | Action::ToggleMedia
        | Action::ToggleTimer
        | Action::ToggleLauncher
        | Action::ToggleSystem
        | Action::ToggleClipboard
        | Action::ToggleFiles => [0.0; 4],
    }
}

/// The bar is on every page; the home page adds one tile per module.
pub fn actions(modules: Modules, locked: bool) -> Vec<Action> {
    let mut a = TABS.to_vec();
    if modules.page == Page::Home {
        a.extend(TILES.map(|tile| tile.1));
    }
    if modules.timer_visible() {
        a.extend([
            Action::Countdown,
            Action::Pomodoro,
            Action::TimerPrimary,
            Action::TimerReset,
            Action::TimerSettings,
        ]);
    }
    if modules.launcher_visible() {
        a.extend([
            Action::AddShortcut,
            Action::FavoriteFilter,
            Action::PreviousShortcuts,
            Action::NextShortcuts,
        ]);
        for row in 0..3 {
            a.extend([
                Action::Launch(row),
                Action::Pin(row),
                Action::EditShortcut(row),
            ]);
        }
    }
    if modules.system_visible() {
        a.push(Action::SystemMeasures);
    }
    if locked && (modules.clipboard_visible() || modules.files_visible()) {
        a.push(Action::Unlock);
        return a;
    }
    if modules.clipboard_visible() {
        a.extend([
            Action::PreviousItems,
            Action::NextItems,
            Action::ClipboardClear,
        ]);
        for row in 0..ITEM_ROWS {
            a.extend([Action::ClipboardCopy(row), Action::ClipboardRemove(row)]);
        }
    }
    if modules.files_visible() {
        a.extend([Action::PreviousItems, Action::NextItems, Action::FilesAdd]);
        for row in 0..ITEM_ROWS {
            a.extend([
                Action::FilesOpen(row),
                Action::FilesReveal(row),
                Action::FilesRemove(row),
            ]);
        }
    }
    a
}
pub fn hit(x: f64, y: f64, modules: Modules, locked: bool) -> Option<Action> {
    actions(modules, locked).into_iter().find(|a| {
        let r = rect(*a);
        x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
    })
}
pub fn text_rect(r: [f64; 4], scale: f64) -> TextRect {
    TextRect {
        left: (r[0] * scale).round() as i32,
        top: (r[1] * scale).round() as i32,
        right: (r[2] * scale).round() as i32,
        bottom: (r[3] * scale).round() as i32,
    }
}
/// Name, hint and icon chip areas inside a home tile.
pub fn tile_text(open: Action) -> [[f64; 4]; 3] {
    let [x, y, right, bottom] = rect(open);
    [
        [x + 41.0, y + 4.0, right - 6.0, y + 21.0],
        [x + 41.0, y + 20.0, right - 6.0, bottom - 3.0],
        [x + 8.0, y + 6.0, x + 34.0, y + 32.0],
    ]
}
pub fn paint(pixels: &mut [u32], size: (i32, i32), scale: f64, modules: Modules, f: &Feedback) {
    let px = |r: [f64; 4]| r.map(|n| n * scale);
    if modules.timer_visible() {
        theme::rounded(pixels, size, px(SEGMENTS), 10.0 * scale, theme::SURFACE);
    }
    for a in actions(modules, f.locked) {
        if row_of(a).is_some_and(|row| row >= f.items)
            || !f.paged && matches!(a, Action::PreviousItems | Action::NextItems)
        {
            continue;
        }
        let r = px(rect(a));
        let in_bar = tab_name(a).is_some();
        let selected = a == current_tab(modules.page);
        // The open tab wears a pill and the timer modes sit in their track.
        let rest = match a {
            _ if selected => theme::HOVER,
            _ if in_bar => crate::BACKGROUND,
            Action::Unlock => theme::accent(),
            Action::TimerPrimary => crate::mix(crate::BACKGROUND, theme::accent(), 0.32),
            _ => theme::SURFACE,
        };
        let fill = if f.pressed == Some(a) {
            theme::PRESSED
        } else if f.hover == Some(a) {
            if a == Action::Unlock {
                crate::mix(rest, 0xffffff, 0.12)
            } else if in_bar && !selected {
                // Lighter than the pill, so the pointer never looks like the open page.
                theme::SURFACE
            } else {
                theme::HOVER
            }
        } else {
            rest
        };
        let tile = TILES.iter().position(|(_, open, ..)| *open == a);
        let radius = if tile.is_some() {
            16.0
        } else if in_bar {
            13.0
        } else {
            10.0
        };
        let (line, width) = if f.focus == Some(a) {
            (theme::accent(), 2.0 * scale)
        } else {
            (fill, 0.0)
        };
        theme::button(pixels, size, r, radius * scale, line, fill, width);
        if let Some(index) = tile {
            let enabled = modules.enabled(TILES[index].0);
            let tint = if enabled {
                COLORS[index]
            } else {
                theme::SELECTED
            };
            // A solid disc with a white glyph, as in the iOS control centre.
            theme::rounded(pixels, size, px(tile_text(a)[2]), 13.0 * scale, tint);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Settings check boxes and saved values are matched by position.
    #[test]
    fn tiles_follow_the_catalog_order() {
        let tiles: Vec<ModuleId> = TILES.iter().map(|tile| tile.0).collect();
        let catalog: Vec<ModuleId> = island_core::modules::CATALOG.iter().map(|m| m.id).collect();
        assert_eq!(tiles, catalog);
    }
    /// A tile is one button: its whole surface opens the module, enabled or not.
    #[test]
    fn home_tiles_open_and_the_bar_is_on_every_page() {
        let mut m = Modules::default();
        m.set_enabled(ModuleId::Media, false);
        for (_, open, ..) in TILES {
            let r = rect(open);
            assert_eq!(hit(r[0] + 1.0, r[1] + 1.0, m, false), Some(open));
            assert_eq!(hit(r[2] - 1.0, r[3] - 1.0, m, false), Some(open));
        }
        for page in [Page::Home, Page::Media, Page::Clipboard] {
            m.page = page;
            assert!(actions(m, false).starts_with(&TABS));
        }
        assert_eq!(hit(20.0, 20.0, m, false), Some(Action::Home));
        assert_eq!(hit(350.0, 20.0, m, false), Some(Action::Preferences));
        for (index, (_, open, _, name)) in TILES.into_iter().enumerate() {
            let tab = Action::Tab(index as u8);
            assert_eq!(open_of(tab), open);
            assert_eq!(tab_name(tab), Some(name));
        }
        // The page name is not a control, and the media controls stay below the bar.
        assert!(hit(TAB_NAME[0] + 1.0, TAB_NAME[1] + 1.0, m, false).is_none());
        const { assert!(TAB_NAME[2] <= 334.0) };
        for action in crate::media::ACTIONS {
            assert!(crate::media::rect(action)[1] >= 33);
        }
    }
    #[test]
    fn the_wheel_walks_the_enabled_tabs_and_stops_at_both_ends() {
        let mut m = Modules {
            page: Page::Home,
            ..Default::default()
        };
        assert_eq!(neighbour(m, -1), None);
        assert_eq!(neighbour(m, 1), Some(Action::OpenMedia));
        m.page = Page::System;
        // The clipboard is off by default: the wheel passes over it without asking.
        assert_eq!(neighbour(m, 1), Some(Action::OpenFiles));
        m.page = Page::Files;
        assert_eq!(neighbour(m, 1), None);
        assert_eq!(neighbour(m, -1), Some(Action::OpenSystem));
    }
    #[test]
    fn every_page_has_disjoint_reachable_controls_inside_the_panel() {
        for page in [
            Page::Home,
            Page::Media,
            Page::Timer,
            Page::Launcher,
            Page::System,
            Page::Clipboard,
            Page::Files,
        ] {
            let modules = Modules {
                page,
                clipboard_enabled: true,
                ..Default::default()
            };
            for locked in [false, true] {
                let all = actions(modules, locked);
                assert!(all.contains(&current_tab(page)));
                for a in &all {
                    let r = rect(*a);
                    assert_eq!(
                        hit((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0, modules, locked),
                        Some(*a),
                        "{page:?} {a:?}"
                    );
                    // Every control stays inside the rounded body.
                    for x in [r[0] + 4.0, r[2] - 4.0] {
                        for y in [r[1] + 4.0, r[3] - 4.0] {
                            assert!(
                                island_core::distance(x, y, 384.0, 168.0, 30.0) <= 0.0,
                                "{page:?} {a:?}"
                            );
                        }
                    }
                    for b in all.iter().filter(|b| *b != a) {
                        let s = rect(*b);
                        assert!(
                            r[2] <= s[0] || s[2] <= r[0] || r[3] <= s[1] || s[3] <= r[1],
                            "{page:?}: {a:?} overlaps {b:?}"
                        );
                    }
                }
            }
        }
    }
    /// A protected page keeps the bar and offers only the unlock button.
    #[test]
    fn a_locked_page_only_unlocks() {
        let mut m = Modules::default();
        for page in [Page::Clipboard, Page::Files] {
            m.page = page;
            m.clipboard_enabled = true;
            let mut expected = TABS.to_vec();
            expected.push(Action::Unlock);
            assert_eq!(actions(m, true), expected);
            assert!(!actions(m, false).contains(&Action::Unlock));
        }
        m.page = Page::Timer;
        assert!(!actions(m, true).contains(&Action::Unlock));
    }
}
