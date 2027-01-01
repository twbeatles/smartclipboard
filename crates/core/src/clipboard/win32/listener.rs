//! Clipboard-change listener (Single Responsibility: message pump).
//!
//! A hidden message-only window receives `WM_CLIPBOARDUPDATE`; the window
//! procedure only wakes a worker that coalesces bursts and runs the
//! blocking pipeline off the pump.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::bindings::{
    to_wide, AddClipboardFormatListener, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetMessageW, GetModuleHandleW, PostMessageW, RegisterClassW,
    RemoveClipboardFormatListener, TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE,
    WNDCLASSW,
};

static CALLBACK: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

unsafe extern "system" fn window_proc(
    hwnd: isize,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_CLIPBOARDUPDATE => {
            if let Some(cb) = CALLBACK.get() {
                cb();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

pub struct ClipboardListenerHandle {
    running: Arc<AtomicBool>,
    hwnd: isize,
}

impl Drop for ClipboardListenerHandle {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if self.hwnd != 0 {
            unsafe {
                RemoveClipboardFormatListener(self.hwnd);
                PostMessageW(self.hwnd, 0x0012 /* WM_QUIT */, 0, 0);
            }
        }
    }
}

/// Starts an event-driven Windows clipboard listener using AddClipboardFormatListener
pub fn start_clipboard_listener<F>(callback: F) -> ClipboardListenerHandle
where
    F: Fn() + Send + Sync + 'static,
{
    let callback = Arc::new(callback);
    let running = Arc::new(AtomicBool::new(true));
    // The window procedure must return at once: it only wakes the worker,
    // which coalesces bursts and runs the blocking pipeline off the pump.
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let notifier = tx.clone();
    let _ = CALLBACK.set(Box::new(move || {
        // `channel()` is unbounded, so this never blocks the pump.
        let _ = notifier.send(());
    }));
    {
        let worker = Arc::clone(&callback);
        let alive = Arc::clone(&running);
        thread::spawn(move || {
            while alive.load(Ordering::SeqCst) {
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(()) => {
                        while rx.try_recv().is_ok() {}
                        if alive.load(Ordering::SeqCst) {
                            worker();
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }
    let (hwnd_tx, hwnd_rx) = std::sync::mpsc::channel();

    let r_clone = running.clone();
    thread::spawn(move || unsafe {
        let class_name = to_wide("SmartClipboardListenerClass");
        let h_instance = GetModuleHandleW(null_mut());

        let wnd_class = WNDCLASSW {
            style: 0,
            lpfn_wnd_proc: window_proc,
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: 0,
            h_cursor: 0,
            hbr_background: 0,
            lpsz_menu_name: null_mut(),
            lpsz_class_name: class_name.as_ptr(),
        };

        RegisterClassW(&wnd_class);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            0,
            h_instance,
            null_mut(),
        );

        if hwnd != 0 {
            AddClipboardFormatListener(hwnd);
            let _ = hwnd_tx.send(hwnd);

            let mut msg: MSG = std::mem::zeroed();
            while r_clone.load(Ordering::SeqCst) && GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            RemoveClipboardFormatListener(hwnd);
            DestroyWindow(hwnd);
        } else {
            let _ = hwnd_tx.send(0);
        }
    });

    let hwnd = hwnd_rx.recv().unwrap_or(0);
    ClipboardListenerHandle { running, hwnd }
}
