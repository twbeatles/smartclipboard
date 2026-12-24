//! Window operations GPUI does not expose, plus the single-instance lock.

use std::thread;

use gpui_kit::{Pixels, Size, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, POINT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, IsIconic, IsWindow,
    SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, HWND_TOPMOST, SWP_SHOWWINDOW, SW_HIDE,
    SW_RESTORE,
};

/// A top-level window of this or another process.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NativeWindow(isize);

impl NativeWindow {
    pub fn of(window: &Window) -> Option<Self> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get())),
            _ => None,
        }
    }

    pub fn foreground() -> Option<Self> {
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_null()).then_some(Self(hwnd as isize))
    }

    fn hwnd(self) -> HWND {
        self.0 as HWND
    }

    pub fn hide(self) {
        unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
    }

    pub fn focus(self) {
        unsafe {
            if IsWindow(self.hwnd()) != 0 {
                SetForegroundWindow(self.hwnd());
            }
        }
    }

    pub fn bring_to_front(self) {
        unsafe {
            if IsIconic(self.hwnd()) != 0 {
                ShowWindow(self.hwnd(), SW_RESTORE);
            }
            SetForegroundWindow(self.hwnd());
        }
    }

    /// Shows the window on top, centered on the monitor under the cursor.
    pub fn show_centered_at_cursor(self, size: Size<Pixels>) {
        unsafe {
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi_x, mut dpi_y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

            let scale = dpi_x as f32 / 96.0;
            let width = (f32::from(size.width) * scale).round() as i32;
            let height = (f32::from(size.height) * scale).round() as i32;
            let work = info.rcWork;
            SetWindowPos(
                self.hwnd(),
                HWND_TOPMOST,
                work.left + (work.right - work.left - width) / 2,
                work.top + (work.bottom - work.top - height) / 2,
                width,
                height,
                SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.hwnd());
        }
    }
}

/// Held by the first process; later launches signal it and exit.
pub struct SingleInstance {
    show_event: HANDLE,
}

impl SingleInstance {
    /// Returns `None` when another instance is running, after asking it to
    /// show its window. The mutex handle stays open until the process ends.
    pub fn acquire() -> Option<Self> {
        unsafe {
            let show_event = CreateEventW(
                std::ptr::null(),
                0,
                0,
                w!("Local\\SmartClipboardPro.Desktop.Show"),
            );
            let mutex = CreateMutexW(
                std::ptr::null(),
                0,
                w!("Local\\SmartClipboardPro.Desktop.Instance"),
            );
            if GetLastError() == ERROR_ALREADY_EXISTS {
                // This process may take the foreground; pass that right on.
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(show_event);
                CloseHandle(show_event);
                CloseHandle(mutex);
                return None;
            }
            Some(Self { show_event })
        }
    }

    pub fn on_second_launch(self, callback: impl Fn() + Send + 'static) {
        let event = self.show_event as isize;
        thread::spawn(move || {
            while unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
                callback();
            }
        });
    }
}
