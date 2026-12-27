//! Text-only clipboard access. Honors the exclusion formats that password managers set.
//! Nothing is logged: neither contents nor lengths reach the diagnostics file.
use island_core::clipboard::MAX_CHARS;
use std::{io, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::{GlobalFree, HWND},
        System::{DataExchange::*, Memory::*},
    },
    w,
};

const UNICODE_TEXT: u32 = 13; // CF_UNICODETEXT

#[derive(Debug, PartialEq, Eq)]
pub enum Capture {
    Text(String),
    /// The source application asked monitors and histories to ignore this content.
    Excluded,
    NotText,
    TooLong,
    Busy,
}

struct Open;
impl Open {
    /// Another application may hold the clipboard for a few milliseconds.
    fn acquire(owner: HWND) -> Option<Self> {
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // SAFETY: a successful open is paired with CloseClipboard by Drop.
            if unsafe { OpenClipboard(owner) } != 0 {
                return Some(Self);
            }
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this value only exists while our open succeeded.
        unsafe {
            CloseClipboard();
        }
    }
}

/// Reads a DWORD flag format while the clipboard is open.
unsafe fn flag(format: u32) -> Option<u32> {
    // SAFETY: the handle belongs to the clipboard and is only locked while it stays open.
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() || GlobalSize(handle) < 4 {
            return None;
        }
        let pointer = GlobalLock(handle).cast::<u32>();
        if pointer.is_null() {
            return None;
        }
        let value = pointer.read_unaligned();
        GlobalUnlock(handle);
        Some(value)
    }
}

pub fn read() -> Capture {
    // SAFETY: all handles are borrowed from the clipboard while it is open; the text is
    // bounded by GlobalSize even when the source omitted its terminating zero.
    unsafe {
        let present = |format: u32| format != 0 && IsClipboardFormatAvailable(format) != 0;
        if present(RegisterClipboardFormatW(w!(
            "ExcludeClipboardContentFromMonitorProcessing"
        ))) || present(RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")))
        {
            return Capture::Excluded;
        }
        if !present(UNICODE_TEXT) {
            return Capture::NotText;
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        let Some(_open) = Open::acquire(null_mut()) else {
            return Capture::Busy;
        };
        // An unreadable opt-out is treated as an opt-out.
        if present(history) && flag(history) != Some(1) {
            return Capture::Excluded;
        }
        let handle = GetClipboardData(UNICODE_TEXT);
        if handle.is_null() {
            return Capture::NotText;
        }
        let units = GlobalSize(handle) / 2;
        let pointer = GlobalLock(handle).cast::<u16>();
        if pointer.is_null() {
            return Capture::NotText;
        }
        let data = std::slice::from_raw_parts(pointer, units);
        let length = data.iter().position(|&c| c == 0).unwrap_or(units);
        let result = if length > MAX_CHARS * 2 {
            Capture::TooLong
        } else {
            Capture::Text(String::from_utf16_lossy(&data[..length]))
        };
        GlobalUnlock(handle);
        result
    }
}

/// Puts one history item back. It stays local: cloud synchronization is declined.
pub fn write(owner: HWND, text: &str) -> io::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: the owner window is ours; each moveable block is handed to the system only on
    // success, otherwise freed here.
    unsafe {
        let cloud = RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"));
        let _open =
            Open::acquire(owner).ok_or_else(|| io::Error::other("Presse-papiers occupé"))?;
        if EmptyClipboard() == 0 {
            return Err(io::Error::last_os_error());
        }
        set(UNICODE_TEXT, &bytes)?;
        if cloud != 0 {
            set(cloud, &0u32.to_le_bytes())?;
        }
    }
    Ok(())
}
unsafe fn set(format: u32, bytes: &[u8]) -> io::Result<()> {
    // SAFETY: the block is at least bytes.len() long while locked.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if block.is_null() {
            return Err(io::Error::last_os_error());
        }
        let pointer = GlobalLock(block).cast::<u8>();
        if pointer.is_null() {
            let error = io::Error::last_os_error();
            GlobalFree(block);
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
        GlobalUnlock(block);
        if SetClipboardData(format, block).is_null() {
            let error = io::Error::last_os_error();
            GlobalFree(block);
            return Err(error);
        }
    }
    Ok(())
}
