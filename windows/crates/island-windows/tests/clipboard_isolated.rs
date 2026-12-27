//! Clipboard adapter check inside a private window station. Each station has its own
//! clipboard, so the user's clipboard is never read or modified. This test owns its
//! process; if isolation cannot be established it stops before any clipboard access.
use island_windows::clipboard::{Capture, read, write};
use windows_sys::{
    Win32::{
        Foundation::GENERIC_ALL,
        System::{
            DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, StationsAndDesktops::*,
        },
        UI::WindowsAndMessaging::*,
    },
    w,
};

unsafe fn put(format: u32, value: u32) {
    // SAFETY: caller holds the clipboard of the private station.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, 4);
        assert!(!block.is_null());
        GlobalLock(block).cast::<u32>().write_unaligned(value);
        GlobalUnlock(block);
        assert!(!SetClipboardData(format, block).is_null());
    }
}

#[test]
fn private_station_roundtrip_and_password_manager_exclusions() {
    // SAFETY: a new anonymous station and desktop, assigned to this test process only.
    unsafe {
        let original = GetProcessWindowStation();
        let station = CreateWindowStationW(std::ptr::null(), 0, GENERIC_ALL, std::ptr::null());
        if station.is_null() || station == original {
            eprintln!("SKIPPED: no private window station; the clipboard was not touched");
            return;
        }
        assert_ne!(SetProcessWindowStation(station), 0);
        assert_eq!(GetProcessWindowStation(), station);
        // Handles differ even for one object: the name is what proves the isolation.
        let mut name = [0u16; 256];
        assert_ne!(
            GetUserObjectInformationW(
                GetProcessWindowStation(),
                UOI_NAME,
                name.as_mut_ptr().cast(),
                std::mem::size_of_val(&name) as u32,
                std::ptr::null_mut(),
            ),
            0
        );
        let length = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..length]);
        if name.is_empty() || name.eq_ignore_ascii_case("WinSta0") {
            SetProcessWindowStation(original);
            eprintln!("SKIPPED: the station is not private; the clipboard was not touched");
            return;
        }
        let desktop = CreateDesktopW(
            w!("IslandClipboardTest"),
            std::ptr::null(),
            std::ptr::null(),
            0,
            GENERIC_ALL,
            std::ptr::null(),
        );
        assert!(!desktop.is_null());
        std::thread::spawn({
            let desktop = desktop as isize;
            move || {
                assert_ne!(SetThreadDesktop(desktop as _), 0);
                let owner = CreateWindowExW(
                    0,
                    w!("STATIC"),
                    w!("Island.Clipboard.Test"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    GetModuleHandleW(std::ptr::null()),
                    std::ptr::null(),
                );
                assert!(!owner.is_null());
                // The session keeps this station between runs: start from a known state.
                // Reached only once its name has proven it is not the interactive one.
                let empty = || {
                    assert_ne!(OpenClipboard(owner), 0);
                    assert_ne!(EmptyClipboard(), 0);
                    CloseClipboard();
                };
                empty();
                assert_eq!(read(), Capture::NotText, "an empty station reports no text");

                write(owner, "Éléphant\r\nsur deux lignes").unwrap();
                assert_eq!(read(), Capture::Text("Éléphant\r\nsur deux lignes".into()));
                let cloud = RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"));
                assert_ne!(IsClipboardFormatAvailable(cloud), 0);

                write(owner, &"x".repeat(9000)).unwrap();
                assert_eq!(read(), Capture::TooLong);

                for (name, value, expected) in [
                    (w!("ExcludeClipboardContentFromMonitorProcessing"), 0, false),
                    (w!("CanIncludeInClipboardHistory"), 0, false),
                    (w!("CanIncludeInClipboardHistory"), 1, true),
                ] {
                    write(owner, "secret du gestionnaire").unwrap();
                    assert_ne!(OpenClipboard(owner), 0);
                    put(RegisterClipboardFormatW(name), value);
                    CloseClipboard();
                    assert_eq!(matches!(read(), Capture::Text(_)), expected);
                }
                empty();
                DestroyWindow(owner);
            }
        })
        .join()
        .unwrap();
        SetProcessWindowStation(original);
        CloseDesktop(desktop);
        CloseWindowStation(station);
    }
}
