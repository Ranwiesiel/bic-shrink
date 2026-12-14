//! Path collection from `IShellItemArray` and unique request-file writing.

use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::core::{Result, GUID, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemArray, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
};

use crate::request::{render, RequestSpec};

/// Collect usable file-system paths from a selection. One bad item is skipped;
/// it never fails the whole batch. `SIGDN_DESKTOPABSOLUTEPARSING` is the
/// documented fallback when `SIGDN_FILESYSPATH` is unavailable.
pub fn collect_paths(items: &IShellItemArray) -> Result<Vec<PathBuf>> {
    collect_paths_with(items, |item, sigdn| unsafe { item.GetDisplayName(sigdn) })
}

/// Injectable variant used by the fallback test: `display_name` stands in for
/// `IShellItem::GetDisplayName` so a single item can simulate a failure.
fn collect_paths_with<F>(items: &IShellItemArray, mut display_name: F) -> Result<Vec<PathBuf>>
where
    F: FnMut(&IShellItem, SIGDN) -> Result<PWSTR>,
{
    let count = unsafe { items.GetCount()? };
    let mut paths = Vec::with_capacity(count as usize);

    for index in 0..count {
        let item = match unsafe { items.GetItemAt(index) } {
            Ok(item) => item,
            Err(_) => continue,
        };

        for sigdn in [SIGDN_FILESYSPATH, SIGDN_DESKTOPABSOLUTEPARSING] {
            let name = match display_name(&item, sigdn) {
                Ok(name) if !name.is_null() => name,
                _ => continue,
            };
            // Display names are CoTaskMem-owned; `PWSTR::to_string` fails for
            // unpaired UTF-16 surrogates, which cannot be represented in UTF-8
            // JSON. Such an item is skipped (documented limitation).
            let text = unsafe { name.to_string() };
            unsafe { CoTaskMemFree(Some(name.as_ptr().cast::<c_void>())) };
            if let Ok(text) = text {
                if !text.is_empty() {
                    paths.push(PathBuf::from(text));
                    break;
                }
            }
        }
    }
    Ok(paths)
}

/// Write a schema-1 request to a fresh `bic-<pid>-<GUID>.json` under `dir`.
/// `create_new` makes concurrent invocations allocate distinct names.
pub fn write_request(dir: &Path, spec: &RequestSpec) -> std::io::Result<PathBuf> {
    let json = render(spec);
    for _ in 0..16 {
        let guid = GUID::new().map_err(std::io::Error::from)?;
        let path = dir.join(format!(
            "bic-{}-{}.json",
            std::process::id(),
            guid_string(guid)
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(json.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a unique request file name",
    ))
}

fn guid_string(guid: GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;

    use windows::core::{Result, GUID, PCWSTR};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        IShellItemArray, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
    };

    /// Each test thread needs its own COM apartment for the shell APIs.
    pub(crate) struct ComApartment {
        initialized: bool,
    }

    impl ComApartment {
        pub(crate) fn new() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            Self {
                initialized: hr.is_ok(),
            }
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.initialized {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
        }
    }

    pub(crate) fn unique_temp_file(tag: &str) -> PathBuf {
        let guid = GUID::new().expect("GUID::new must work");
        std::env::temp_dir().join(format!(
            "bic-test-{}-{}-{:08x}.txt",
            tag,
            std::process::id(),
            guid.data1
        ))
    }

    /// Real shell items: `SHParseDisplayName` → IDLists → `IShellItemArray`.
    pub(crate) fn shell_item_array(paths: &[PathBuf]) -> Result<IShellItemArray> {
        let mut pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        for path in paths {
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let mut pidl = std::ptr::null_mut();
            unsafe {
                SHParseDisplayName(PCWSTR::from_raw(wide.as_ptr()), None, &mut pidl, 0, None)?;
            }
            pidls.push(pidl);
        }

        let array = unsafe { SHCreateShellItemArrayFromIDLists(&pidls) };
        for pidl in pidls {
            unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(pidl.cast::<c_void>())) };
        }
        array
    }

    /// Request files written by this process, identified by the `bic-<pid>-` prefix.
    pub(crate) fn request_files() -> std::collections::HashSet<PathBuf> {
        let prefix = format!("bic-{}-", std::process::id());
        std::fs::read_dir(std::env::temp_dir())
            .expect("temp dir must be readable")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().starts_with(&prefix))
                    .unwrap_or(false)
                    && path
                        .extension()
                        .map(|ext| ext.eq_ignore_ascii_case("json"))
                        .unwrap_or(false)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::RequestSpec;
    use crate::test_serial;
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use test_support::{request_files, shell_item_array, unique_temp_file, ComApartment};
    use windows::core::Error;
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::UI::Shell::SIGDN_FILESYSPATH;

    fn assert_contains_path(paths: &[PathBuf], expected: &Path) {
        // The shell returns the long form of every component, while
        // `temp_dir()` can hand back an 8.3 short name (the CI runner's TEMP
        // is `C:\Users\RUNNER~1\...`). Canonicalize both sides so the
        // comparison is about the file, not about how the path was spelled.
        let canonical =
            |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let wanted = canonical(expected);
        let wanted = wanted.to_string_lossy().to_string();
        assert!(
            paths.iter().any(|got| canonical(got)
                .to_string_lossy()
                .eq_ignore_ascii_case(&wanted)),
            "missing {wanted} in {paths:?}"
        );
    }

    #[test]
    fn collect_paths_unicode_and_spaces() {
        let _guard = test_serial();
        let _com = ComApartment::new();
        let expected = vec![
            unique_temp_file("space name"),
            unique_temp_file("rocket 🚀"),
        ];
        for path in &expected {
            std::fs::write(path, b"x").expect("source file");
        }

        let array = shell_item_array(&expected).expect("real IShellItemArray");
        let paths = collect_paths(&array).expect("collect_paths must succeed");
        assert_eq!(paths.len(), 2);
        for path in &expected {
            assert_contains_path(&paths, path);
        }

        for path in &expected {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn collect_paths_falls_back_to_parsing_display_name() {
        let _guard = test_serial();
        let _com = ComApartment::new();
        let expected = vec![
            unique_temp_file("fallback a"),
            unique_temp_file("fallback 🚀 b"),
        ];
        for path in &expected {
            std::fs::write(path, b"x").expect("source file");
        }

        let array = shell_item_array(&expected).expect("real IShellItemArray");
        let first_fails = Cell::new(true);
        let paths = collect_paths_with(&array, |item, sigdn| unsafe {
            if sigdn == SIGDN_FILESYSPATH && first_fails.replace(false) {
                return Err(Error::from_hresult(E_FAIL));
            }
            item.GetDisplayName(sigdn)
        })
        .expect("fallback must still yield both paths");

        assert_eq!(paths.len(), 2);
        for path in &expected {
            assert_contains_path(&paths, path);
        }
        assert!(!first_fails.get(), "the closure must have been called");

        for path in &expected {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn write_request_writes_utf8_json() {
        let _guard = test_serial();
        let dir = std::env::temp_dir();
        let spec = RequestSpec {
            action: "preset",
            target_bytes: 512_000,
            paths: vec![PathBuf::from("C:\\My Files\\🚀.txt")],
            show_custom_ui: false,
        };

        let first = write_request(&dir, &spec).expect("first request");
        let second = write_request(&dir, &spec).expect("second request");
        assert_ne!(first, second, "request names must be unique");

        for path in [&first, &second] {
            let bytes = std::fs::read(path).expect("request file must exist");
            let text = String::from_utf8(bytes).expect("request JSON must be UTF-8");
            assert!(text.contains("\"origin\":\"win-shell\""), "{text}");
            let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
            assert_eq!(value["schema"], 1);
            assert_eq!(value["origin"], "win-shell");
            assert_eq!(value["paths"][0], "C:\\My Files\\🚀.txt");
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            assert!(
                name.starts_with(&format!("bic-{}-", std::process::id())),
                "unexpected request name: {name}"
            );
            let _ = std::fs::remove_file(path);
        }

        assert_eq!(request_files().len(), 0, "tests must leave no residue");
    }
}
