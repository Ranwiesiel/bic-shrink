//! Golden corpus: each fixture is compressed with `bic --json` and the report
//! is checked against a hand-written manifest. The manifest asserts what
//! *should* happen for a given input, not a snapshot of whatever the engine
//! currently does. PDF fixtures arrive with the PDF engine in Task 20.

use std::path::{Path, PathBuf};
use std::process::Output;

use bic_ipc::{JobReport, Warning};
use serde::Deserialize;

fn corpus(p: impl AsRef<Path>) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(p)
}

#[derive(Debug, Deserialize)]
struct Manifest {
    case: Vec<Case>,
}

#[derive(Debug, Deserialize)]
struct Case {
    /// Path relative to `corpus/`; stays `PathBuf` from the manifest through
    /// to `Command` — never converted to `String` for path handling.
    file: PathBuf,
    /// The `--target` argument, e.g. `500kb`.
    target: String,
    expect_reached: bool,
    expect_max_bytes: Option<u64>,
    expect_pages: Option<u32>,
    expect_warnings: Vec<Warning>,
}

/// Run one case with output redirected to a throwaway directory so the
/// committed corpus fixtures are never modified by a test run. The caller
/// keeps that directory alive until all assertions (including the future PDF
/// page-count check, which reads the produced file) have finished.
fn run_bic(case: &Case, out_dir: &Path) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_bic"))
        .args([
            "compress",
            "--target",
            case.target.as_str(),
            "--json",
            "--out-dir",
        ])
        .arg(out_dir)
        .arg("--")
        .arg(corpus(&case.file))
        .output()
        .unwrap()
}

fn parse_json(out: &Output) -> JobReport {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout was not a JobReport: {e}; stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// Placeholder for the PDF cases that land in Task 20: count `/Page` objects,
/// ignoring `/Pages` tree nodes. No current case produces a PDF, so this is
/// only here to keep the manifest's `expect_pages` schema live.
fn pdf_page_count(path: &Path) -> u32 {
    let bytes = std::fs::read(path).unwrap();
    bytes
        .windows(5)
        .enumerate()
        .filter(|(i, w)| *w == b"/Page" && bytes.get(i + 5) != Some(&b's'))
        .count() as u32
}

#[test]
fn every_corpus_case_meets_its_assertions() {
    let manifest: Manifest =
        toml::from_str(&std::fs::read_to_string(corpus("manifest.toml")).unwrap()).unwrap();
    assert!(!manifest.case.is_empty(), "corpus manifest has no cases");

    for case in manifest.case {
        let out_dir = tempfile::tempdir().unwrap();
        let out = run_bic(&case, out_dir.path());
        let rep = parse_json(&out);
        assert_eq!(
            rep.files.len(),
            1,
            "{}: expected exactly one file report",
            case.file.display()
        );
        let file = &rep.files[0];

        assert_eq!(file.reached, case.expect_reached, "{}", case.file.display());
        if let Some(max) = case.expect_max_bytes {
            assert!(file.out_bytes.unwrap() <= max, "{}", case.file.display());
        }
        if let Some(pages) = case.expect_pages {
            assert_eq!(
                pdf_page_count(Path::new(file.output.as_ref().unwrap())),
                pages,
                "{}",
                case.file.display()
            );
        }
        assert_eq!(
            file.warnings,
            case.expect_warnings,
            "{}",
            case.file.display()
        );
    }
}
