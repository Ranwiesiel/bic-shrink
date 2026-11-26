//! Launch `bic-gui.exe` with a single `--request <file>` argument.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{Error, Result, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
use windows::Win32::System::Threading::{
    CreateProcessW, CREATE_BREAKAWAY_FROM_JOB, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    STARTUPINFOW,
};

fn creation_flags(breakaway: bool) -> PROCESS_CREATION_FLAGS {
    if breakaway {
        CREATE_BREAKAWAY_FROM_JOB
    } else {
        PROCESS_CREATION_FLAGS::default()
    }
}

/// `CREATE_BREAKAWAY_FROM_JOB` can be denied when Explorer's surrogate is in a
/// job that forbids breaking away. Retry once without that flag only then.
pub fn should_retry_without_breakaway(err: &Error) -> bool {
    err.code() == HRESULT::from_win32(ERROR_ACCESS_DENIED.0)
}

/// Build the mutable, NUL-terminated command line passed to `CreateProcessW`.
/// Both the executable and the request file are quoted; selected paths never
/// appear in argv — they travel inside the request JSON.
pub fn build_command_line(exe: &Path, request: &Path) -> Vec<u16> {
    let mut line = Vec::new();
    push_quoted(&mut line, exe);
    line.push(b' ' as u16);
    line.extend("--request ".encode_utf16());
    push_quoted(&mut line, request);
    line.push(0);
    line
}

fn push_quoted(out: &mut Vec<u16>, path: &Path) {
    // Windows paths cannot contain `"`, so this is an unambiguous quoting.
    out.push(b'"' as u16);
    out.extend(path.as_os_str().encode_wide());
    out.push(b'"' as u16);
}

/// Start the GUI in the caller's desktop (no `CREATE_NO_WINDOW`) and return
/// immediately: the child is never waited for.
pub fn spawn_gui(exe: &Path, request: &Path, breakaway: bool) -> Result<()> {
    let mut application: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut command_line = build_command_line(exe, request);

    #[cfg(test)]
    record_test_command_line(&command_line);

    let mut startup = STARTUPINFOW::default();
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut process_info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = creation_flags(breakaway);

    unsafe {
        CreateProcessW(
            PCWSTR::from_raw(application.as_mut_ptr()),
            Some(PWSTR::from_raw(command_line.as_mut_ptr())),
            None,
            None,
            false,
            flags,
            None,
            None::<&PCWSTR>,
            &startup,
            &mut process_info,
        )?;
        // Closing the handles does not wait for the child to finish.
        let _ = CloseHandle(process_info.hProcess);
        let _ = CloseHandle(process_info.hThread);
    }
    Ok(())
}

#[cfg(test)]
static LAST_COMMAND_LINE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub(crate) fn record_test_command_line(wide: &[u16]) {
    let end = wide
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(wide.len());
    let text = String::from_utf16_lossy(&wide[..end]);
    if let Ok(mut slot) = LAST_COMMAND_LINE.lock() {
        *slot = Some(text);
    }
}

#[cfg(test)]
pub(crate) fn take_test_command_line() -> Option<String> {
    LAST_COMMAND_LINE.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows::core::{Error, HRESULT};

    #[test]
    fn retry_decision_only_for_access_denied() {
        let access_denied = Error::from_hresult(HRESULT::from_win32(5));
        assert!(should_retry_without_breakaway(&access_denied));

        // 0x80070005 is the HRESULT encoding of Win32 error 5 and must not be
        // used as a negative case here.
        for code in [2u32, 3, 32, 87, 267] {
            let other = Error::from_hresult(HRESULT::from_win32(code));
            assert!(
                !should_retry_without_breakaway(&other),
                "code {code} must not trigger a retry"
            );
        }
    }

    #[test]
    fn creation_flags_breakaway_only_and_never_no_window() {
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        let with = creation_flags(true).0;
        let without = creation_flags(false).0;
        assert_ne!(with & CREATE_BREAKAWAY_FROM_JOB.0, 0);
        assert_eq!(without, 0);
        assert_eq!(with & CREATE_NO_WINDOW.0, 0);
        assert_eq!(without & CREATE_NO_WINDOW.0, 0);
    }

    #[test]
    fn command_line_is_quoted_and_carries_only_the_request() {
        let exe = PathBuf::from("C:\\Program Files\\bic-gui.exe");
        let request = PathBuf::from("C:\\Temp\\bic-1234-abcdef.json");
        let wide = build_command_line(&exe, &request);
        let line = String::from_utf16(&wide).expect("command line is valid UTF-16");

        assert!(line.contains("--request"));
        assert!(line.contains("\"C:\\Program Files\\bic-gui.exe\""));
        assert!(line.contains("\"C:\\Temp\\bic-1234-abcdef.json\""));
        assert!(!line.contains("C:\\My Files\\selected 🚀.txt"));
    }

    #[test]
    fn spawn_gui_nonexistent_exe_returns_error_without_launching() {
        let _guard = crate::test_serial();
        let exe = PathBuf::from(format!(
            "C:\\bic-does-not-exist-{}-{}.exe",
            std::process::id(),
            windows::core::GUID::new().expect("GUID").data1
        ));
        let request = std::env::temp_dir().join("bic-nonexistent-request.json");
        assert!(spawn_gui(&exe, &request, true).is_err());
    }
}
