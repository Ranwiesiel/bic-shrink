//! `Invoke` timing harness (M3b Task 7).
//!
//! Builds a real `IShellItemArray` of 500 temporary files, calls
//! `IExplorerCommand::Invoke` 100 times, times each call with `Instant`,
//! computes nearest-rank p50/p95, and writes
//! `docs/superpowers/2026-11-26-m3b-invoke-bench.md`. Every call must return
//! `S_OK`; a failure aborts the harness rather than being dropped as a sample.
//!
//! The GUI launch is a real `CreateProcessW` through the production
//! `spawn_gui` path. To keep the run self-contained, the harness stages a copy
//! of **itself** as `<module-dir>\bic-gui.exe`; that child sees
//! `BIC_INVOKE_BENCH_CHILD` in its inherited environment and exits at once,
//! so no compression job runs and no child processes linger. Request writing
//! and process creation are still real and run on the production worker; the
//! timed `Invoke` path is COM path collection only.

use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::{ComObject, GUID, PCWSTR};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IExplorerCommand, IShellItemArray, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
};

use bic_win_shell::command::ExplorerCommand;
use bic_win_shell::verb::{VerbKey, DEV_CLSID};

const ITEM_COUNT: usize = 500;
const INVOKE_CALLS: usize = 100;
const P50_TARGET_MS: f64 = 5.0;
const CHILD_ENV: &str = "BIC_INVOKE_BENCH_CHILD";
const REPORT_REL: &str = "docs/superpowers/2026-11-26-m3b-invoke-bench.md";

fn main() {
    // Staged stub child: exit immediately; never re-enter the benchmark.
    if std::env::var_os(CHILD_ENV).is_some() {
        return;
    }

    let _apartment = Apartment::new();
    let gui = stage_gui_stub();
    // Inherited by every child spawned through CreateProcessW (no env is
    // passed explicitly), so the stub knows to exit instead of benchmarking.
    std::env::set_var(CHILD_ENV, "1");

    let sources = make_sources(ITEM_COUNT);
    let array = shell_item_array(&sources).expect("real IShellItemArray with 500 items");
    let command: IExplorerCommand =
        ComObject::new(ExplorerCommand::new(VerbKey::To1Mb, DEV_CLSID)).into_interface();

    let mut samples = Vec::with_capacity(INVOKE_CALLS);
    for call in 1..=INVOKE_CALLS {
        let start = Instant::now();
        let result = unsafe { command.Invoke(&array, None::<&IBindCtx>) };
        let micros = start.elapsed().as_micros() as u64;
        assert!(
            result.is_ok(),
            "Invoke call {call}/{INVOKE_CALLS} did not return S_OK: {result:?}"
        );
        samples.push(micros);
    }

    let mut sorted = samples.clone();
    sorted.sort_unstable();
    let p50 = nearest_rank(&sorted, 0.50);
    let p95 = nearest_rank(&sorted, 0.95);
    let pass = p50 as f64 / 1000.0 < P50_TARGET_MS;

    let report_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../")
        .join(REPORT_REL);
    let report = render(&samples, p50, p95, pass, &gui);
    if let Some(parent) = report_path.parent() {
        fs::create_dir_all(parent).expect("docs/superpowers directory");
    }
    fs::write(&report_path, &report).expect("write invoke bench report");

    println!(
        "invoke-bench: {INVOKE_CALLS} Invoke calls over {ITEM_COUNT} paths; all returned S_OK"
    );
    println!("p50: {:.3} ms ({} us)", p50 as f64 / 1000.0, p50);
    println!("p95: {:.3} ms ({} us)", p95 as f64 / 1000.0, p95);
    println!(
        "target p50 < {P50_TARGET_MS:.1} ms: {}",
        if pass {
            "PASS"
        } else {
            "FAIL — escalate in ledger"
        }
    );
    println!("wrote {}", report_path.display());

    // The production Invoke defers CreateProcessW to a worker. Wait for the
    // queued spawns before removing the staged stub so no worker launches a
    // deleted executable and the measurement stays self-contained.
    bic_win_shell::spawn::wait_for_pending_spawns();
    cleanup(&sources, &gui);
}

/// Nearest-rank percentile over a sorted slice; `idx = ceil(p*n) - 1`.
fn nearest_rank(sorted: &[u64], p: f64) -> u64 {
    assert!(!sorted.is_empty(), "no samples");
    let rank = (p * sorted.len() as f64).ceil() as isize - 1;
    sorted[rank.clamp(0, sorted.len() as isize - 1) as usize]
}

struct Apartment {
    initialized: bool,
}

impl Apartment {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}

fn stage_gui_stub() -> PathBuf {
    let current = std::env::current_exe().expect("current exe");
    let dir = current.parent().expect("exe parent directory");
    let target = dir.join("bic-gui.exe");
    if target.is_file() {
        // Never reuse an unrelated pre-existing `bic-gui.exe`: it may be the
        // real GUI, which would leave windows and engine jobs behind because it
        // does not honour CHILD_ENV. The expected stub is a byte-exact copy of
        // this harness. Fail loudly rather than measuring a different binary.
        let expected = fs::read(&current).expect("read harness binary for stub verification");
        let actual = fs::read(&target).expect("read pre-existing bic-gui.exe");
        assert_eq!(
            actual, expected,
            "pre-existing bic-gui.exe is not the expected self-stub; refusing to reuse it"
        );
    } else {
        fs::copy(&current, &target).expect("stage self-exiting GUI stub");
    }
    target
}

fn make_sources(count: usize) -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(count);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    for index in 0..count {
        let id = GUID::new().expect("GUID::new must work");
        let path = std::env::temp_dir().join(format!(
            "bic-invoke-bench-{stamp}-{index:03}-{}.txt",
            id.data1
        ));
        fs::write(&path, b"x").expect("source file");
        paths.push(path);
    }
    paths
}

fn shell_item_array(paths: &[PathBuf]) -> windows::core::Result<IShellItemArray> {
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
        unsafe { CoTaskMemFree(Some(pidl.cast::<c_void>())) };
    }
    array
}

fn cleanup(sources: &[PathBuf], gui: &Path) {
    for path in sources {
        let _ = fs::remove_file(path);
    }
    let prefix = format!("bic-{}-", std::process::id());
    if let Ok(entries) = fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_request = path
                .file_name()
                .map(|name| name.to_string_lossy().starts_with(&prefix))
                .unwrap_or(false)
                && path
                    .extension()
                    .map(|ext| ext.eq_ignore_ascii_case("json"))
                    .unwrap_or(false);
            if is_request {
                let _ = fs::remove_file(path);
            }
        }
    }
    let _ = fs::remove_file(gui);
}

fn render(samples: &[u64], p50: u64, p95: u64, pass: bool, gui: &Path) -> String {
    let mut out = String::new();
    out.push_str("# M3b — `Invoke` timing harness\n\n");
    out.push_str(&format!("Generated: {} (UTC)\n\n", utc_stamp()));
    out.push_str("Command: `cargo run -p bic-win-shell --example invoke_bench --release --features win-shell`\n\n");
    out.push_str("## Method\n\n");
    out.push_str("- A real STA COM apartment builds a real `IShellItemArray` of 500 unique temporary files through `SHParseDisplayName` + `SHCreateShellItemArrayFromIDLists`.\n");
    out.push_str(&format!("- `IExplorerCommand::Invoke` is called {INVOKE_CALLS} times on the production `ExplorerCommand` (`bic.to1mb`, dev CLSID); each call is timed with `Instant`.\n"));
    out.push_str("- **Every call is asserted to return `S_OK`**; a failure aborts the harness, it is never dropped as a sample.\n");
    out.push_str("- p50/p95 are nearest-rank percentiles (`ceil(p*n) - 1`) over sorted per-call microseconds.\n");
    out.push_str("- Request writing and the real `CreateProcessW` run on the production deferred-spawn worker, so the timed `Invoke` path is COM path collection alone. The harness stages a copy of itself as `bic-gui.exe` in the example's module directory and sets an inherited env var so the child exits immediately: **no engine job runs and no child processes linger**. It waits for queued spawns before cleanup.\n");
    out.push_str("- Request files are written to `%TEMP%` by the production path, then removed by the harness; the staged stub and the 500 source files are also removed. No residue is left behind.\n");
    out.push_str("- Measurement only: the 5 ms target is recorded, not silently retargeted. A p50 at or above target is escalated in the SDD ledger.\n\n");
    out.push_str("## Environment\n\n");
    out.push_str("| Field | Value |\n| --- | --- |\n");
    out.push_str(&format!(
        "| CPU | {} |\n",
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".into())
    ));
    out.push_str(&format!(
        "| Logical processors | {} |\n",
        std::env::var("NUMBER_OF_PROCESSORS").unwrap_or_else(|_| "unknown".into())
    ));
    out.push_str(&format!(
        "| OS / arch | {} / {} |\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("| Staged GUI stub | `{}` |\n\n", gui.display()));

    out.push_str("## Results\n\n");
    out.push_str("| Metric | Value |\n| --- | --- |\n");
    out.push_str(&format!("| Selection items | {ITEM_COUNT} |\n"));
    out.push_str(&format!("| `Invoke` calls | {INVOKE_CALLS} |\n"));
    out.push_str(&format!(
        "| Calls returning `S_OK` | {}/{} |\n",
        samples.len(),
        INVOKE_CALLS
    ));
    out.push_str(&format!(
        "| p50 | {:.3} ms ({} us) |\n",
        p50 as f64 / 1000.0,
        p50
    ));
    out.push_str(&format!(
        "| p95 | {:.3} ms ({} us) |\n",
        p95 as f64 / 1000.0,
        p95
    ));
    out.push_str(&format!("| Target p50 | < {P50_TARGET_MS:.1} ms |\n"));
    out.push_str(&format!(
        "| Result | {} |\n\n",
        if pass {
            "PASS — p50 under 5 ms"
        } else {
            "**FAIL — p50 at or above 5 ms; record the number and escalate in the SDD ledger; do not retarget**"
        }
    ));

    out.push_str("| Call | `Invoke` (us) | ms |\n| ---: | ---: | ---: |\n");
    for (index, sample) in samples.iter().enumerate() {
        out.push_str(&format!(
            "| {} | {} | {:.3} |\n",
            index + 1,
            sample,
            *sample as f64 / 1000.0
        ));
    }
    out
}

fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        sod / 3_600,
        (sod % 3_600) / 60,
        sod % 60
    )
}
