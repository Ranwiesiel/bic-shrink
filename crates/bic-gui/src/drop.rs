//! Native in-window file-drop hook.
//!
//! Windows registers a `WM_DROPFILES` subclass on the Slint window and feeds
//! `Vec<PathBuf>` into the UI channel. Every other platform compiles to a
//! no-op so the rest of the GUI source stays platform-neutral.

use std::path::PathBuf;
use std::sync::mpsc;

/// Decode the UTF-16 units an `HDROP` supplies into a `PathBuf`.
///
/// `from_utf16_lossy` keeps surrogate pairs (emoji and other astral-plane
/// characters) and never turns a path into lossy bytes; unpaired surrogates
/// become U+FFFD rather than failing the whole drop.
pub fn decode_wide_path(units: &[u16]) -> PathBuf {
    PathBuf::from(String::from_utf16_lossy(units))
}

/// Whether this build can accept files dropped onto the running window.
#[cfg(windows)]
pub fn is_supported() -> bool {
    true
}

/// Whether this build can accept files dropped onto the running window.
#[cfg(not(windows))]
pub fn is_supported() -> bool {
    false
}

/// Install the drop hook on `window`; each dropped batch is sent to `sink` as
/// a `Vec<PathBuf>`.
///
/// On Windows the native handle only exists after an event-loop iteration
/// following `show()`, so callers install from the first-frame callback. If
/// the handle is missing, this returns an error and the caller may retry.
#[cfg(windows)]
pub fn install(window: &slint::Window, sink: mpsc::SyncSender<Vec<PathBuf>>) -> anyhow::Result<()> {
    platform::install(window, sink)
}

/// Non-Windows builds keep the same interface but never register a hook.
#[cfg(not(windows))]
pub fn install(
    _window: &slint::Window,
    _sink: mpsc::SyncSender<Vec<PathBuf>>,
) -> anyhow::Result<()> {
    Ok(())
}

/// Slint can create the native window several event-loop iterations after
/// `show()`, so a single first-frame install attempt can silently disable
/// drag-and-drop. The UI pump ticks this bounded retry once per 16 ms frame.
const INSTALL_ATTEMPTS: usize = 10;

pub struct Installer {
    left: usize,
    sink: Option<mpsc::SyncSender<Vec<PathBuf>>>,
}

impl Installer {
    pub fn new(sink: mpsc::SyncSender<Vec<PathBuf>>) -> Self {
        Self {
            left: INSTALL_ATTEMPTS,
            sink: Some(sink),
        }
    }

    /// Try once; returns `true` while another pump tick should retry. On the
    /// last failure it logs exactly once and stops, so a process never loses
    /// drop support quietly just because the handle arrived late.
    pub fn tick(&mut self, window: &slint::Window) -> bool {
        let Some(sink) = self.sink.take() else {
            return false;
        };
        if !is_supported() {
            return false;
        }
        self.left = self.left.saturating_sub(1);
        match install(window, sink.clone()) {
            Ok(()) => false,
            Err(_) if self.left > 0 => {
                self.sink = Some(sink);
                true
            }
            Err(err) => {
                eprintln!(
                    "bic-gui: cannot install drop hook after {INSTALL_ATTEMPTS} attempts: {err:#}"
                );
                false
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::decode_wide_path;
    use anyhow::{anyhow, bail};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::mpsc::SyncSender;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, TRUE, WPARAM};
    // In windows-sys 0.61 the comctl32 subclass functions are exposed under
    // `UI::Shell` (the DLL is still comctl32.dll), not `UI::Controls`.
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, RemoveWindowSubclass,
        SetWindowSubclass, HDROP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_DROPFILES, WM_NCDESTROY};

    /// One hook per window in the M1 GUI; a distinct id keeps coexistence with
    /// any subclass winit itself installs safe.
    const SUBCLASS_ID: usize = 1;

    /// State owned by the subclass callback. Leaked with `Box::into_raw` and
    /// freed once, on `WM_NCDESTROY`, after the subclass is removed.
    struct DropState {
        sink: SyncSender<Vec<PathBuf>>,
    }

    pub(super) fn install(
        window: &slint::Window,
        sink: SyncSender<Vec<PathBuf>>,
    ) -> anyhow::Result<()> {
        // Slint's `Window::window_handle()` returns a wrapper; the raw handle
        // itself comes from the `raw_window_handle::HasWindowHandle` impl.
        let handle = window.window_handle();
        let raw = handle
            .window_handle()
            .map_err(|err| anyhow!("no native window handle for the drop hook: {err}"))?;
        let RawWindowHandle::Win32(win32) = raw.as_raw() else {
            bail!("the native window handle is not a Win32 HWND");
        };
        // `raw-window-handle` uses NonZeroIsize; windows-sys uses *mut c_void.
        let hwnd = win32.hwnd.get() as HWND;

        unsafe {
            DragAcceptFiles(hwnd, TRUE);
        }
        let state = Box::into_raw(Box::new(DropState { sink }));
        let installed =
            unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, state as usize) };
        if installed == 0 {
            // `SetWindowSubclass` failed: we still own the box, so reclaim it.
            unsafe { drop(Box::from_raw(state)) };
            bail!("cannot install the WM_DROPFILES subclass");
        }
        Ok(())
    }

    /// `SUBCLASSPROC` for windows-sys 0.61: (hwnd, msg, wparam, lparam, id,
    /// ref_data) -> LRESULT. `ref_data` is our leaked `DropState` pointer.
    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        ref_data: usize,
    ) -> LRESULT {
        if msg == WM_DROPFILES {
            // `wParam` of WM_DROPFILES is the HDROP handle. The box is alive
            // until WM_NCDESTROY, which cannot be delivered before this call.
            let state = &*(ref_data as *const DropState);
            let hdrop = wparam as HDROP;
            // Passing u32::MAX with no buffer asks for the file count.
            let count = DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0);
            let mut paths = Vec::with_capacity(count as usize);
            for index in 0..count {
                // A zero-length query returns the character count, excluding
                // the trailing NUL that the real query writes.
                let needed = DragQueryFileW(hdrop, index, ptr::null_mut(), 0) as usize;
                let mut units = vec![0u16; needed + 1];
                let copied =
                    DragQueryFileW(hdrop, index, units.as_mut_ptr(), units.len() as u32) as usize;
                units.truncate(copied);
                paths.push(decode_wide_path(&units));
            }
            // A closed UI receiver only means the window is going away; the
            // HDROP must still be released so the shell frees its memory.
            let _ = state.sink.send(paths);
            DragFinish(hdrop);
            return 0;
        }

        let result = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == WM_NCDESTROY {
            // Last message for this HWND: detach first, then reclaim the box.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                drop(Box::from_raw(ref_data as *mut DropState));
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn wide_path_decoding_preserves_unicode_and_emoji() {
        // "C:\分析\📄.pdf" as UTF-16 units -> the exact same PathBuf. 📄 is
        // outside the BMP, so its UTF-16 form is a surrogate pair: a lossy or
        // byte-oriented conversion would silently corrupt the filename.
        let path = "C:\\分析\\📄.pdf";
        let units: Vec<u16> = path.encode_utf16().collect();
        assert_eq!(units.len(), path.chars().count() + 1);
        assert_eq!(decode_wide_path(&units), PathBuf::from(path));
    }

    #[test]
    fn unsupported_platforms_report_no_drop() {
        #[cfg(not(windows))]
        assert!(!is_supported());
    }
}
