//! The closed island lets clicks reach the window behind it. Such a window receives no
//! mouse message, so Windows raw input reports the mouse instead: event-driven, registered
//! only while the island is closed and shown. No polling, no hook, nothing consumed.
use super::*;
use island_core::dwell::{Dwell, Timer};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};

/// Time the pointer has to rest on the closed island to open it.
const DELAY: u32 = 1000;
/// Movement, in DIP, still counted as resting.
const SLACK: f64 = 4.0;
/// Button presses and wheel turns.
const PRESSES: u32 = RI_MOUSE_LEFT_BUTTON_DOWN
    | RI_MOUSE_RIGHT_BUTTON_DOWN
    | RI_MOUSE_MIDDLE_BUTTON_DOWN
    | RI_MOUSE_BUTTON_4_DOWN
    | RI_MOUSE_BUTTON_5_DOWN
    | RI_MOUSE_WHEEL
    | RI_MOUSE_HWHEEL;

#[derive(Default)]
pub(super) struct View {
    pub dwell: Dwell,
    /// The window carries WS_EX_TRANSPARENT and receives raw mouse input.
    pub passing: bool,
}

/// Asks for every mouse report on behalf of this window, or stops with `None`.
fn listen(target: Option<HWND>) -> io::Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1, // generic desktop
        usUsage: 2,     // mouse
        dwFlags: if target.is_some() {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: target.unwrap_or(null_mut()),
    };
    // SAFETY: one complete descriptor, read during the call.
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn pressed(input: HRAWINPUT) -> bool {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: Windows writes at most `size` bytes into the local structure.
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            (&mut raw as *mut RAWINPUT).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE {
        return false;
    }
    // SAFETY: a mouse report fills the mouse member; both union views are plain integers.
    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
    u32::from(flags) & PRESSES != 0
}

impl App {
    /// The island is closed, shown and not being moved.
    pub(super) fn passes_clicks(&self) -> bool {
        self.settings.appearance.click_through
            && !self.hidden
            && !self.transition.expanded
            && self.moving.is_none()
            && !self.move_armed
    }

    /// Matches the window to `passes_clicks`; called whenever that may have changed.
    pub(super) fn click_through_sync(&mut self) -> io::Result<()> {
        let passes = self.passes_clicks();
        if self.hwnd.is_null() || passes == self.through.passing {
            return Ok(());
        }
        // Listen first: a window that passes clicks but hears nothing could not be opened.
        if passes {
            listen(Some(self.hwnd))?;
        }
        // SAFETY: extended style of this thread's own window; every other bit is kept.
        unsafe {
            SetLastError(0);
            let old = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            if old == 0 && GetLastError() != 0 {
                return Err(io::Error::last_os_error());
            }
            // Layered + transparent routes input to windows of other processes too.
            let new = if passes {
                old | WS_EX_TRANSPARENT as isize
            } else {
                old & !(WS_EX_TRANSPARENT as isize)
            };
            SetLastError(0);
            if SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new) == 0 && GetLastError() != 0 {
                return Err(io::Error::last_os_error());
            }
            if SetWindowPos(
                self.hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        self.through.passing = passes;
        if !passes {
            listen(None)?;
        }
        Ok(())
    }

    /// Before the window goes away.
    pub(super) fn click_through_stop(&mut self) {
        if std::mem::take(&mut self.through.passing) {
            let _ = listen(None);
        }
    }

    /// One report from the mouse, anywhere on the desktop.
    pub(super) fn raw_mouse(&mut self, input: HRAWINPUT) {
        if !self.through.passing || !self.passes_clicks() {
            return;
        }
        let mut point = POINT::default();
        // SAFETY: writes one local point.
        if unsafe { GetCursorPos(&mut point) } == 0 {
            return;
        }
        let slack = (SLACK * self.scale).round() as i32;
        match self.through.dwell.pointer(
            self.contains(point),
            [point.x, point.y],
            pressed(input),
            slack,
        ) {
            Timer::Start => self.hover_arm(DELAY),
            Timer::Stop => self.hover_disarm(),
            Timer::Keep => {}
        }
    }

    /// A button still held is a click for the window behind or a drag. Only files being
    /// dragged onto the island may open it, to be dropped on it.
    pub(super) fn rest_allowed(&self) -> bool {
        // SAFETY: key state queries only.
        let held = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .into_iter()
            .any(|key| unsafe { GetAsyncKeyState(i32::from(key)) } < 0);
        self.passes_clicks()
            && self.popover.is_none()
            && (!held || self.settings.modules.files_enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hidden owned window: real extended style and raw input registration, no input sent.
    #[test]
    fn only_the_closed_island_lets_clicks_through() {
        let _guard = NATIVE_TEST_LOCK.lock().unwrap();
        // SAFETY: the window is created, used and destroyed on this thread.
        unsafe {
            let styles = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(
                styles,
                w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                172,
                32,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let style = || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut app = App::for_window(hwnd);
            for _ in 0..100 {
                app.click_through_sync().unwrap();
                assert_eq!(style(), styles | WS_EX_TRANSPARENT);
                app.transition.set(true, 0.0, false);
                app.click_through_sync().unwrap();
                assert_eq!(style(), styles);
                app.transition.set(false, 0.0, false);
            }
            app.click_through_sync().unwrap();
            // Moving from the menu, a hidden island and the setting turned off.
            for change in [
                (|a: &mut App| a.move_armed = true) as fn(&mut App),
                |a| a.hidden = true,
                |a| a.settings.appearance.click_through = false,
            ] {
                change(&mut app);
                app.click_through_sync().unwrap();
                assert_eq!(style(), styles);
                app.move_armed = false;
                app.hidden = false;
                app.settings.appearance.click_through = true;
                app.click_through_sync().unwrap();
                assert_eq!(style(), styles | WS_EX_TRANSPARENT);
            }
            app.click_through_stop();
            assert!(!app.through.passing);
            drop(app);
            DestroyWindow(hwnd);
        }
    }
}
