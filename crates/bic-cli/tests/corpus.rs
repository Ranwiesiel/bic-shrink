//! Golden corpus: each fixture is compressed with `bic --json` and the report
//! is checked against a hand-written manifest. The manifest asserts what
//! *should* happen for a given input, not a snapshot of whatever the engine
//! currently does. PDF cases cover the tier-0/1 engine, warnings and page-tree
//! invariance.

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
        // Isolate the instance lock from a running bic-gui on the dev machine.
        .env("BIC_LOCK_PATH", out_dir.join("bic-test.lock"))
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

/// Real page-tree count. A raw `/Page` token scan would also match `/Pages`,
/// `/PageMode`, `/PageLayout` and `/PageLabels`, and would miss pages hidden in
/// an object stream (`/ObjStm`) — which lopdf emits at every final PDF save.
fn pdf_page_count(path: &Path) -> u32 {
    lopdf::Document::load(path).unwrap().get_pages().len() as u32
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
