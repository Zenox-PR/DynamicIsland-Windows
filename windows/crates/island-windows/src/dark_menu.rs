//! Popup menus drawn dark, in the manner of a Mac menu. Windows keeps the behaviour
//! (keyboard, submenus, dismissal, screen reader); only the size and the pixels are ours.
use crate::surface::Surface;
use island_ui::theme;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    UI::{Accessibility::*, Controls::*, HiDpi::*, WindowsAndMessaging::*},
};

const BACK: u32 = 0x2c2c2e;
const LINE: u32 = 0x48484a;
const TEXT: u32 = 0xf5f5f7;
const DIMMED: u32 = 0x76767b;
// DIP, at 96 dpi.
const ROW: f64 = 28.0;
const RULE: f64 = 11.0;
/// Room for the check mark, left of every label.
const GUTTER: f64 = 28.0;
/// Room for the chevron of a submenu, right of every label.
const TRAIL: f64 = 30.0;
const NARROWEST: f64 = 190.0;

fn bgr(rgb: u32) -> u32 {
    (rgb & 0xff) << 16 | (rgb & 0xff00) | (rgb >> 16 & 0xff)
}

struct Look {
    scale: f64,
    dpi: u32,
    font: HFONT,
    icons: HFONT,
    back: HBRUSH,
}

impl Drop for Look {
    fn drop(&mut self) {
        // SAFETY: created by this value and never left selected in a DC.
        unsafe {
            for object in [self.font, self.icons, self.back] {
                if !object.is_null() {
                    DeleteObject(object);
                }
            }
        }
    }
}

#[repr(C)]
struct Item {
    /// First member: screen readers read the name of an owner-drawn item from it.
    name: MSAAMENUINFO,
    look: *const Look,
    /// NUL-terminated; `name` points into it.
    text: Vec<u16>,
    separator: bool,
    submenu: bool,
}

/// What the items point to: keep it until the menu has been destroyed.
pub(crate) struct Skin {
    // Boxed: the menu keeps the address of each item while the vector grows.
    #[allow(clippy::vec_box)]
    items: Vec<Box<Item>>,
    look: Box<Look>,
}

/// High contrast is the user's own choice of colours: the system menu keeps them.
fn high_contrast() -> bool {
    let mut setting = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: read-only system preference into a structure of the declared size.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            setting.cbSize,
            (&mut setting as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && setting.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

/// Dresses a menu and its submenus, for the screen under the mouse. `None` leaves
/// the system menu as it is.
pub(crate) fn apply(menu: HMENU) -> Option<Skin> {
    if high_contrast() {
        return None;
    }
    let mut point = POINT::default();
    let (mut dpi, mut unused) = (96, 96);
    // SAFETY: read-only queries of the cursor and of its monitor.
    unsafe {
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
    }
    let scale = f64::from(dpi) / 96.0;
    let font = |size: f64, face: *const u16| {
        // SAFETY: plain font creation; the Look owns the result.
        unsafe {
            CreateFontW(
                -(size * scale).round() as i32,
                0,
                0,
                0,
                400,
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
    let look = Box::new(Look {
        scale,
        dpi,
        font: font(14.0, windows_sys::w!("Segoe UI Variable Text")),
        icons: font(11.0, windows_sys::w!("Segoe Fluent Icons")),
        // SAFETY: a solid brush owned by the Look.
        back: unsafe { CreateSolidBrush(bgr(BACK)) },
    });
    if look.font.is_null() || look.icons.is_null() || look.back.is_null() {
        return None;
    }
    let mut skin = Skin {
        items: Vec::new(),
        look,
    };
    dress(menu, &mut skin);
    let info = MENUINFO {
        cbSize: size_of::<MENUINFO>() as u32,
        fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
        hbrBack: skin.look.back,
        ..Default::default()
    };
    // SAFETY: the brush lives as long as the skin, which outlives the menu.
    unsafe {
        SetMenuInfo(menu, &info);
    }
    Some(skin)
}

fn dress(menu: HMENU, skin: &mut Skin) {
    // SAFETY: a menu of this thread; every buffer outlives the call that fills it.
    unsafe {
        for index in 0..GetMenuItemCount(menu).max(0) as u32 {
            let mut text = [0u16; 128];
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_SUBMENU | MIIM_STRING,
                dwTypeData: text.as_mut_ptr(),
                cch: text.len() as u32,
                ..Default::default()
            };
            if GetMenuItemInfoW(menu, index, 1, &mut info) == 0 {
                continue;
            }
            let length = text.iter().position(|&c| c == 0).unwrap_or(0);
            let mut item = Box::new(Item {
                name: MSAAMENUINFO {
                    dwMSAASignature: MSAA_MENU_SIG as u32,
                    cchWText: length as u32,
                    pszWText: std::ptr::null_mut(),
                },
                look: &*skin.look,
                text: text[..=length].to_vec(),
                separator: info.fType & MFT_SEPARATOR != 0,
                submenu: !info.hSubMenu.is_null(),
            });
            item.name.pszWText = item.text.as_mut_ptr();
            let dressed = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_DATA,
                fType: info.fType | MFT_OWNERDRAW,
                dwItemData: &*item as *const Item as usize,
                ..Default::default()
            };
            let submenu = info.hSubMenu;
            if SetMenuItemInfoW(menu, index, 1, &dressed) != 0 {
                skin.items.push(item);
            }
            if !submenu.is_null() {
                dress(submenu, skin);
            }
        }
    }
}

/// The item behind the data of an owner-drawn menu entry of this program.
///
/// # Safety
/// `data` must be zero or come from a menu whose `Skin` is still alive.
unsafe fn item<'a>(data: usize) -> Option<&'a Item> {
    // SAFETY: the caller's contract; the signature rejects anything else.
    let item = unsafe { (data as *const Item).as_ref() }?;
    (item.name.dwMSAASignature == MSAA_MENU_SIG as u32).then_some(item)
}

/// The three messages an owner-drawn menu sends to its window. They arrive while the
/// menu is open, hence only from the data carried by the items.
pub(crate) fn message(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    // SAFETY: each message documents what its parameters point to, and the item data
    // is that of a menu still open, so its skin is alive.
    unsafe {
        match msg {
            WM_MEASUREITEM => {
                let measure = (lp as *mut MEASUREITEMSTRUCT).as_mut()?;
                if measure.CtlType != ODT_MENU {
                    return None;
                }
                let entry = item(measure.itemData)?;
                (measure.itemWidth, measure.itemHeight) = size(entry);
                Some(1)
            }
            WM_DRAWITEM => {
                let draw = (lp as *const DRAWITEMSTRUCT).as_ref()?;
                if draw.CtlType != ODT_MENU {
                    return None;
                }
                let entry = item(draw.itemData)?;
                paint(entry, draw);
                Some(1)
            }
            WM_MENUCHAR => first_letter(lp as HMENU, wp as u16),
            _ => None,
        }
    }
}

unsafe fn size(entry: &Item) -> (u32, u32) {
    // SAFETY: the look outlives its items; the screen DC is released.
    unsafe {
        let look = &*entry.look;
        let pixels = |dip: f64| (dip * look.scale).round() as i32;
        if entry.separator {
            return (0, pixels(RULE) as u32);
        }
        let dc = GetDC(std::ptr::null_mut());
        let previous = SelectObject(dc, look.font);
        let mut extent = SIZE::default();
        GetTextExtentPoint32W(
            dc,
            entry.text.as_ptr(),
            entry.name.cchWText as i32,
            &mut extent,
        );
        SelectObject(dc, previous);
        ReleaseDC(std::ptr::null_mut(), dc);
        let width = (extent.cx + pixels(GUTTER + TRAIL)).max(pixels(NARROWEST));
        // Windows adds the width of its own check mark to what is asked.
        let added = GetSystemMetricsForDpi(SM_CXMENUCHECK, look.dpi) - 1;
        ((width - added).max(0) as u32, pixels(ROW) as u32)
    }
}

unsafe fn paint(entry: &Item, draw: &DRAWITEMSTRUCT) {
    // SAFETY: the DC and rectangle of the message; our objects are deselected again.
    unsafe {
        let look = &*entry.look;
        let rect = draw.rcItem;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let Ok(mut surface) = Surface::new(width, height) else {
            return;
        };
        let scale = look.scale;
        let pixels = |dip: f64| (dip * scale).round() as i32;
        let disabled = draw.itemState & (ODS_GRAYED | ODS_DISABLED) != 0;
        let selected = draw.itemState & ODS_SELECTED != 0 && !disabled && !entry.separator;
        {
            let size = surface.size();
            let raster = surface.raster();
            raster.fill(0xff00_0000 | BACK);
            if selected {
                let inset = 5.0 * scale;
                theme::rounded(
                    raster,
                    size,
                    [
                        inset,
                        scale,
                        f64::from(width) - inset,
                        f64::from(height) - scale,
                    ],
                    6.0 * scale,
                    theme::accent(),
                );
            }
            if entry.separator {
                let thickness = pixels(1.0).max(1);
                for y in height / 2..height / 2 + thickness {
                    for x in pixels(14.0)..width - pixels(14.0) {
                        raster[(y * width + x) as usize] = 0xff00_0000 | LINE;
                    }
                }
            }
        }
        if !entry.separator {
            let dc = surface.dc();
            let previous = SelectObject(dc, look.font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                bgr(if disabled {
                    DIMMED
                } else if selected {
                    0xffffff
                } else {
                    TEXT
                }),
            );
            let write = |text: &[u16], left: i32, right: i32, align: u32| {
                let mut area = RECT {
                    left,
                    top: 0,
                    right,
                    bottom: height,
                };
                DrawTextW(
                    dc,
                    text.as_ptr(),
                    text.len() as i32,
                    &mut area,
                    align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            };
            write(
                &entry.text[..entry.name.cchWText as usize],
                pixels(GUTTER),
                width,
                DT_LEFT,
            );
            SelectObject(dc, look.icons);
            if draw.itemState & ODS_CHECKED != 0 {
                write(&[0xE73E], pixels(8.0), pixels(GUTTER - 4.0), DT_CENTER);
            }
            if entry.submenu {
                write(
                    &[0xE76C],
                    width - pixels(26.0),
                    width - pixels(10.0),
                    DT_CENTER,
                );
            }
            SelectObject(dc, previous);
        }
        GdiFlush();
        BitBlt(
            draw.hDC,
            rect.left,
            rect.top,
            width,
            height,
            surface.dc(),
            0,
            0,
            SRCCOPY,
        );
        // Windows would add its own black arrow over the item after this message.
        if entry.submenu {
            ExcludeClipRect(draw.hDC, rect.left, rect.top, rect.right, rect.bottom);
        }
        round(WindowFromDC(draw.hDC));
    }
}

/// Dark frame and rounded corners for the menu window; ignored where Windows does
/// not offer them.
unsafe fn round(window: HWND) {
    if window.is_null() {
        return;
    }
    // SAFETY: each attribute receives a value of its documented size.
    unsafe {
        // Immersive dark mode, rounded corners, border colour.
        for (attribute, value) in [(20u32, 1u32), (33, 2), (34, bgr(LINE))] {
            DwmSetWindowAttribute(window, attribute, (&value as *const u32).cast(), 4);
        }
    }
}

/// Typing the first letter of an entry reaches it, as in a menu drawn by Windows.
unsafe fn first_letter(menu: HMENU, typed: u16) -> Option<LRESULT> {
    let lower = |code: u16| {
        char::from_u32(u32::from(code))
            .and_then(|c| c.to_lowercase().next())
            .unwrap_or_default()
    };
    let (mut matches, mut current) = (Vec::new(), None);
    // SAFETY: the menu named by the message, read item by item.
    unsafe {
        for index in 0..GetMenuItemCount(menu).max(0) as u32 {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_DATA | MIIM_STATE,
                ..Default::default()
            };
            if GetMenuItemInfoW(menu, index, 1, &mut info) == 0 {
                continue;
            }
            if info.fState & MFS_HILITE != 0 {
                current = Some(index);
            }
            if let Some(entry) = item(info.dwItemData)
                && !entry.separator
                && info.fState & MFS_DISABLED == 0
                && lower(entry.text[0]) == lower(typed)
            {
                matches.push(index);
            }
        }
    }
    // One entry runs at once; several are walked through, one key press each.
    let index = matches
        .iter()
        .copied()
        .find(|&index| current.is_none_or(|current| index > current))
        .or_else(|| matches.first().copied())?;
    let action = if matches.len() == 1 {
        MNC_EXECUTE
    } else {
        MNC_SELECT
    };
    Some((action << 16 | index) as LRESULT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::w;

    #[test]
    fn a_dressed_menu_keeps_its_names_states_and_letters() {
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        // SAFETY: a menu and a bitmap owned by the test; nothing is shown.
        unsafe {
            let menu = CreatePopupMenu();
            let submenu = CreatePopupMenu();
            AppendMenuW(submenu, MF_STRING | MF_CHECKED, 3, w!("Coché"));
            AppendMenuW(menu, MF_STRING, 1, w!("Ouvrir"));
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_POPUP, submenu as usize, w!("Aller à"));
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 2, w!("Quitter"));
            let Some(skin) = apply(menu) else {
                // High contrast is on: the system menu is the intended result.
                DestroyMenu(menu);
                return;
            };
            assert_eq!(skin.items.len(), 5);
            let read = |menu: HMENU, index: u32| {
                let mut info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_DATA | MIIM_FTYPE | MIIM_STATE | MIIM_ID,
                    ..Default::default()
                };
                assert_ne!(GetMenuItemInfoW(menu, index, 1, &mut info), 0);
                assert_ne!(info.fType & MFT_OWNERDRAW, 0);
                info
            };
            let first = read(menu, 0);
            assert_eq!(first.wID, 1);
            // What a screen reader reads.
            let name = &*(first.dwItemData as *const MSAAMENUINFO);
            let text = std::slice::from_raw_parts(name.pszWText, name.cchWText as usize);
            assert_eq!(String::from_utf16_lossy(text), "Ouvrir");
            assert_ne!(read(submenu, 0).fState & MFS_CHECKED, 0);
            assert_ne!(read(menu, 3).fState & MFS_DISABLED, 0);

            let measure = |data: usize| {
                let mut m = MEASUREITEMSTRUCT {
                    CtlType: ODT_MENU,
                    itemData: data,
                    ..Default::default()
                };
                assert_eq!(message(WM_MEASUREITEM, 0, &raw mut m as LPARAM), Some(1));
                (m.itemWidth, m.itemHeight)
            };
            let (row, rule) = (measure(first.dwItemData), measure(read(menu, 1).dwItemData));
            assert!(row.0 > 100 && row.1 > rule.1);

            let mut target = Surface::new(200, row.1 as i32).unwrap();
            let mut draw = DRAWITEMSTRUCT {
                CtlType: ODT_MENU,
                itemData: first.dwItemData,
                itemState: ODS_SELECTED,
                hDC: target.dc(),
                rcItem: RECT {
                    left: 0,
                    top: 0,
                    right: 200,
                    bottom: row.1 as i32,
                },
                ..Default::default()
            };
            let middle = (row.1 / 2 * 200 + 190) as usize;
            assert_eq!(message(WM_DRAWITEM, 0, &raw mut draw as LPARAM), Some(1));
            assert_eq!(target.raster()[middle] & 0xffffff, theme::accent());
            draw.itemState = 0;
            message(WM_DRAWITEM, 0, &raw mut draw as LPARAM);
            assert_eq!(target.raster()[middle] & 0xffffff, BACK);

            let letter = |c: char| message(WM_MENUCHAR, c as usize, menu as LPARAM);
            assert_eq!(letter('o'), Some((MNC_EXECUTE << 16) as LRESULT));
            // Greyed entries and unknown letters are left to Windows.
            assert_eq!(letter('q'), None);
            assert_eq!(letter('z'), None);
            DestroyMenu(menu);
        }
    }
}
