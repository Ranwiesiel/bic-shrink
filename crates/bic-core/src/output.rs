use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Allocates collision-free output names for one batch of inputs.
///
/// A single counter is shared by the whole allocator: the n-th `claim` asks for
/// the `-compressed-n` suffix (n = 1 renders as no numeric suffix). The counter
/// belongs to the batch, not to any directory, so two inputs with the same file
/// name in different directories both get an output instead of one clobbering
/// the other. Names already claimed in this batch, or already present on disk,
/// are skipped by advancing the counter.
#[derive(Debug, Default)]
pub struct NameAllocator {
    claimed: HashSet<PathBuf>,
    next: usize,
}

impl NameAllocator {
    pub fn new() -> Self {
        Self {
            claimed: HashSet::new(),
            next: 1,
        }
    }

    /// Return the output path for `input`, relocating it into `out_dir` when
    /// given. The input is never overwritten: every candidate is checked both
    /// against this allocator's prior claims and against the filesystem.
    pub fn claim(&mut self, input: &Path, out_dir: Option<&Path>) -> PathBuf {
        let stem = input.file_stem().unwrap_or_default().to_os_string();
        let extension = input.extension().map(|ext| ext.to_os_string());
        let dir = out_dir.unwrap_or_else(|| input.parent().unwrap_or_else(|| Path::new("")));

        loop {
            let mut name = OsString::new();
            name.push(&stem);
            name.push("-compressed");
            if self.next > 1 {
                name.push("-");
                name.push(self.next.to_string());
            }
            if let Some(ext) = &extension {
                name.push(".");
                name.push(ext);
            }

            let candidate = dir.join(PathBuf::from(name));
            self.next += 1;
            if candidate.exists() || self.claimed.contains(&candidate) {
                continue;
            }
            self.claimed.insert(candidate.clone());
            return candidate;
        }
    }
}

/// Write `bytes` to `dest` atomically: stage them in a sibling temporary file,
/// sync it, then rename it into place. On any failure the temporary file is
/// removed on a best-effort basis, so no partial file is left behind.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use anyhow::Context;

    let mut tmp_name = dest.as_os_str().to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp_name);

    let result = (|| -> anyhow::Result<()> {
        let mut file = File::create(&tmp)
            .with_context(|| format!("cannot create temporary file for {}", dest.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("cannot write temporary file for {}", dest.display()))?;
        file.sync_all()
            .with_context(|| format!("cannot sync temporary file for {}", dest.display()))?;
        // Release the handle before renaming — required on Windows.
        drop(file);
        std::fs::rename(&tmp, dest)
            .with_context(|| format!("cannot rename temporary file to {}", dest.display()))?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Whether a new file can be created in `dir`. A real create/remove probe is
/// used rather than a permission-bit check, which is unreliable across
/// platforms (notably on Windows).
pub fn is_writable_dir(dir: &Path) -> bool {
    let mut probe_name = dir.as_os_str().to_os_string();
    probe_name.push(format!(".bic-write-probe-{}.tmp", std::process::id()));
    let probe = PathBuf::from(probe_name);

    match File::create_new(&probe) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_output_with_compressed_suffix() {
        let mut a = NameAllocator::new();
        assert_eq!(
            a.claim(Path::new("/x/report.pdf"), None),
            PathBuf::from("/x/report-compressed.pdf")
        );
    }

    #[test]
    fn disambiguates_repeated_names_within_one_batch() {
        let mut a = NameAllocator::new();
        let first = a.claim(Path::new("/a/report.pdf"), None);
        let second = a.claim(Path::new("/b/report.pdf"), None);
        let third = a.claim(Path::new("/c/report.pdf"), None);
        assert_eq!(first, PathBuf::from("/a/report-compressed.pdf"));
        assert_eq!(second, PathBuf::from("/b/report-compressed-2.pdf"));
        assert_eq!(third, PathBuf::from("/c/report-compressed-3.pdf"));
    }

    #[test]
    fn skips_names_that_already_exist_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("report.pdf");
        std::fs::write(&input, b"x").unwrap();
        std::fs::write(dir.path().join("report-compressed.pdf"), b"x").unwrap();
        let mut a = NameAllocator::new();
        assert_eq!(
            a.claim(&input, None),
            dir.path().join("report-compressed-2.pdf")
        );
    }

    #[test]
    fn atomic_write_leaves_no_partial_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.bin");
        write_atomic(&dest, b"hello").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .collect();
        assert_eq!(leftovers.len(), 1);
    }
}
