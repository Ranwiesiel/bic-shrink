#![cfg(windows)]

pub mod command;
pub mod enumerator;
pub mod factory;
pub mod paths;
pub mod request;
pub mod spawn;
pub mod verb;

pub use factory::{DllCanUnloadNow, DllGetClassObject};

use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};

/// Number of COM objects created by this server that are still alive.
pub(crate) static LIVE_OBJECTS: AtomicIsize = AtomicIsize::new(0);
/// Server lock count adjusted through `IClassFactory::LockServer`.
pub(crate) static SERVER_LOCKS: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn object_created() {
    LIVE_OBJECTS.fetch_add(1, Ordering::Release);
}

pub(crate) fn object_destroyed() {
    LIVE_OBJECTS.fetch_sub(1, Ordering::Release);
}

/// Directory containing this DLL, used for the GUI executable and icon resource.
pub(crate) fn module_dir() -> PathBuf {
    unsafe {
        let mut module: HMODULE = std::mem::zeroed();
        let address = PCWSTR(crate::factory::DllGetClassObject as *const u16);
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        if GetModuleHandleExW(flags, address, &mut module).is_ok() {
            use std::os::windows::ffi::OsStringExt;
            // A fixed 260-unit buffer silently lost long paths. GetModuleFileNameW
            // returns the buffer capacity on truncation (with
            // ERROR_INSUFFICIENT_BUFFER on modern Windows), so grow until the
            // returned length fits and a NUL-terminated path is available.
            let mut capacity = 260usize;
            while capacity <= 1 << 20 {
                let mut buffer = vec![0u16; capacity];
                let length = GetModuleFileNameW(Some(module), &mut buffer) as usize;
                if length == 0 {
                    break;
                }
                if length < buffer.len() {
                    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
                    return path
                        .parent()
                        .map_or_else(PathBuf::new, |parent| parent.to_path_buf());
                }
                capacity *= 2;
            }
        }
    }
    PathBuf::new()
}

/// Allocates a NUL-terminated UTF-16 string with `CoTaskMemAlloc`, as required
/// by every `PWSTR` out-parameter of `IExplorerCommand`.
pub(crate) fn alloc_pwstr(value: &str) -> windows::core::Result<PWSTR> {
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let raw = unsafe { CoTaskMemAlloc(wide.len() * std::mem::size_of::<u16>()) };
    if raw.is_null() {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_OUTOFMEMORY,
        ));
    }
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), raw.cast::<u16>(), wide.len()) };
    Ok(PWSTR::from_raw(raw.cast::<u16>()))
}

#[cfg(test)]
pub(crate) fn test_serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Copies a COM-allocated string and frees it with the matching allocator.
#[cfg(test)]
pub(crate) unsafe fn read_and_free(value: PWSTR) -> String {
    let text = unsafe { value.to_string() }.expect("COM string must be valid UTF-16");
    unsafe {
        windows::Win32::System::Com::CoTaskMemFree(Some(value.as_ptr().cast::<std::ffi::c_void>()))
    };
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn module_dir_resolves_a_real_directory() {
        let dir = super::module_dir();
        assert!(!dir.as_os_str().is_empty(), "module_dir must not be empty");
        assert!(
            dir.is_dir(),
            "module_dir must point at a directory: {dir:?}"
        );
    }
}
