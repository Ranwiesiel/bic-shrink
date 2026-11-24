//! Optional Ghostscript tier 2 — the final accelerator, never a dependency.
//!
//! Pure-Rust tiers 0/1 remain the default. Ghostscript is detected at runtime,
//! never bundled and never required; when it is absent the engine behaves
//! exactly as before. This is the only subprocess in `bic-core`, isolated here
//! behind a wasm-safe boundary so the crate still compiles for
//! `wasm32-unknown-unknown`.
//!
//! Sandboxing in M0 relies on `-dSAFER`, `-dBATCH`/`-dNOPAUSE`, null stdin and
//! stdout, private temp files and a hard wall-clock timeout. A full Windows job
//! object (or an OS-level sandbox on other hosts) is out of scope for M0: the
//! process is still a normal child of the application and is not isolated from
//! the user's session or network by the kernel. Do not read that guarantee into
//! this module.

use anyhow::Context as _;
#[cfg(target_arch = "wasm32")]
use std::path::PathBuf;

/// Validate a Ghostscript result before any of its bytes can leave this module.
/// Lives outside the native `cfg` so it is compiled on every target (including
/// the wasm purity gate) and so both callers share one definition.
///
/// A zero exit status is not enough: gs can emit a partial or non-PDF payload.
/// Parsing plus a page-count check pins the "no pages lost" guarantee.
pub fn validate_gs_output(bytes: &[u8], expected_pages: u32) -> anyhow::Result<()> {
    let doc = lopdf::Document::load_mem(bytes).context("Ghostscript output is not a PDF")?;
    let pages = doc.get_pages().len();
    if pages != expected_pages as usize {
        anyhow::bail!("Ghostscript output has {pages} pages, expected {expected_pages}");
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::ffi::{OsStr, OsString};
    use std::fs;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use anyhow::Context as _;

    /// Hard wall-clock ceiling for a subprocess fed an untrusted PDF.
    const TIMEOUT: Duration = Duration::from_secs(120);
    const POLL_INTERVAL: Duration = Duration::from_millis(100);
    /// Keep the tail of gs's diagnostics, not an unbounded blob.
    const STDERR_TAIL_BYTES: usize = 4096;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    /// Locate a usable Ghostscript executable without ever bundling one.
    ///
    /// `$BIC_GS_PATH` wins; otherwise the conventional names are looked up by
    /// scanning `PATH` with `std::env::split_paths` (no `which` crate, no shell).
    pub fn gs_available() -> Option<PathBuf> {
        if let Some(explicit) = std::env::var_os("BIC_GS_PATH") {
            let path = PathBuf::from(explicit);
            if is_executable_file(&path) {
                return Some(path);
            }
        }
        for name in ["gswin64c.exe", "gs"] {
            if let Some(path) = find_on_path(OsStr::new(name)) {
                return Some(path);
            }
        }
        None
    }

    fn is_executable_file(path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(path)
                .map(|meta| meta.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    fn find_on_path(name: &OsStr) -> Option<PathBuf> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
        None
    }

    /// Removes every temp file on success, error, cancellation and timeout.
    struct Cleanup([PathBuf; 3]);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            for path in &self.0 {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn unique_stamp() -> String {
        format!(
            "{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// `create_new` refuses to follow a pre-planted symlink or clobber an
    /// existing file in a shared temp directory.
    fn create_private(path: &Path) -> anyhow::Result<fs::File> {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .context("creating Ghostscript temp file")
    }

    /// Rewrite a PDF with Ghostscript's `pdfwrite` device. No rasterisation:
    /// the output stays vector/text PDF with downsampled JPEG images.
    pub fn tier2(bytes: &[u8], dpi: u32, quality: u8) -> anyhow::Result<Vec<u8>> {
        let gs = gs_available().context("Ghostscript is not available")?;

        let dir = std::env::temp_dir();
        let stamp = unique_stamp();
        let input = dir.join(format!("bic-gs-{stamp}-in.pdf"));
        let output = dir.join(format!("bic-gs-{stamp}-out.pdf"));
        let errlog = dir.join(format!("bic-gs-{stamp}-err.log"));
        let _cleanup = Cleanup([input.clone(), output.clone(), errlog.clone()]);

        let mut input_file = create_private(&input)?;
        input_file
            .write_all(bytes)
            .context("writing Ghostscript input")?;
        let _output_file = create_private(&output)?;
        let stderr_file = create_private(&errlog)?;

        // Build `-sOutputFile=<path>` from OsStr pieces: a live path is never a String.
        let mut output_arg = OsString::from("-sOutputFile=");
        output_arg.push(&output);

        let mut child = Command::new(&gs)
            .arg("-dSAFER")
            .arg("-dBATCH")
            .arg("-dNOPAUSE")
            .arg("-sDEVICE=pdfwrite")
            .arg("-dPDFSETTINGS=/ebook")
            .arg(format!("-dColorImageResolution={dpi}"))
            .arg(format!("-dJPEGQ={quality}"))
            .arg(output_arg)
            .arg(&input)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr_file))
            .spawn()
            .context("spawning Ghostscript")?;

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= TIMEOUT => {
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!("Ghostscript exceeded the 120 s wall-clock limit");
                }
                Ok(None) => std::thread::sleep(POLL_INTERVAL),
                Err(err) => {
                    // A polling failure must not leave a child running.
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!("polling Ghostscript: {err}");
                }
            }
        };

        if !status.success() {
            anyhow::bail!("Ghostscript exited with {status}: {}", stderr_tail(&errlog));
        }
        let out = fs::read(&output).context("reading Ghostscript output")?;
        if out.is_empty() {
            anyhow::bail!(
                "Ghostscript produced an empty PDF: {}",
                stderr_tail(&errlog)
            );
        }
        // A zero exit status is not proof of a usable PDF. Reject a partial or
        // malformed payload here, with gs diagnostics attached, before it can
        // reach exec.rs and the user's output file.
        lopdf::Document::load_mem(&out).with_context(|| {
            format!(
                "Ghostscript output is not a parseable PDF: {}",
                stderr_tail(&errlog)
            )
        })?;
        Ok(out)
    }

    fn stderr_tail(path: &Path) -> String {
        let Ok(mut file) = fs::File::open(path) else {
            return String::new();
        };
        let Ok(len) = file.metadata().map(|meta| meta.len()) else {
            return String::new();
        };
        let start = len.saturating_sub(STDERR_TAIL_BYTES as u64);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return String::new();
        }
        let mut buf = Vec::with_capacity((len - start) as usize);
        if file.read_to_end(&mut buf).is_err() {
            return String::new();
        }
        String::from_utf8_lossy(&buf).trim().to_owned()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{gs_available, tier2};

#[cfg(target_arch = "wasm32")]
pub fn gs_available() -> Option<PathBuf> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn tier2(_bytes: &[u8], _dpi: u32, _quality: u8) -> anyhow::Result<Vec<u8>> {
    Err(anyhow::anyhow!("ghostscript tier 2 is unavailable on wasm"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn reports_absence_rather_than_failing() {
        // No assumption about the host: either gs exists and runs, or it is reported absent.
        match gs_available() {
            None => {}
            Some(p) => assert!(p.exists()),
        }
    }

    #[test]
    fn tier2_is_never_reached_when_gs_is_missing() {
        if gs_available().is_some() {
            return;
        }
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        assert!(tier2(&src, 150, 75).is_err());
    }

    #[test]
    fn validate_gs_output_accepts_a_parseable_pdf_with_the_expected_pages() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        let pages = lopdf::Document::load_mem(&src).unwrap().get_pages().len() as u32;
        assert!(validate_gs_output(&src, pages).is_ok());
    }

    #[test]
    fn validate_gs_output_rejects_non_pdf_bytes() {
        assert!(validate_gs_output(b"this is not a pdf", 1).is_err());
    }

    #[test]
    fn validate_gs_output_rejects_a_truncated_pdf() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        assert!(validate_gs_output(&src[..64], 12).is_err());
    }

    #[test]
    fn validate_gs_output_rejects_a_page_count_mismatch() {
        // thesis.pdf really has two pages; claiming three must be rejected.
        let src = std::fs::read(fixture("thesis.pdf")).unwrap();
        assert!(validate_gs_output(&src, 3).is_err());
    }
}
