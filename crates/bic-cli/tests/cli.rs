use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../bic-core/tests/fixtures")
        .join(name)
}

/// A `bic` command pointed at a private instance-lock file under `dir`, so a
/// running `bic-gui` on a developer machine cannot make these tests wait 120 s
/// for the cross-process lock.
fn bic(dir: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_bic"));
    command.env("BIC_LOCK_PATH", dir.join("bic-test.lock"));
    command
}

#[test]
fn exit_code_4_when_every_file_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    // `photo.jpg` is reachable at 10kb (7,889 B); the PNG fixture's floor is
    // 10,130 B, so it is genuinely unreachable at that target.
    let f = dir.path().join("big.png");
    std::fs::copy(fixture("screenshot.png"), &f).unwrap();
    let out = bic(dir.path())
        .args(["compress", "--target", "10kb", "--"])
        .arg(&f)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(4),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn merge_subcommand_produces_one_pdf_with_all_pages() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.jpg");
    let b = dir.path().join("b.png");
    std::fs::copy(fixture("photo.jpg"), &a).unwrap();
    std::fs::copy(fixture("tiny.png"), &b).unwrap();
    let out = bic(dir.path())
        .args(["merge", "--target", "200kb", "--json", "--"])
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rep: bic_ipc::JobReport = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rep.files.len(), 1);
    let output = rep.files[0].output.as_ref().unwrap();
    let bytes = std::fs::read(output).unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),
        2
    );
}

#[test]
fn json_mode_emits_a_parseable_report() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("photo.jpg");
    std::fs::copy(fixture("photo.jpg"), &f).unwrap();
    let out = bic(dir.path())
        .args(["compress", "--target", "40kb", "--json", "--"])
        .arg(&f)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let rep: bic_ipc::JobReport = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rep.schema, 1);
    assert!(rep.files[0].reached);
}

#[test]
fn busy_lock_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("bic.lock");
    let held = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock)
        .unwrap();
    held.try_lock().unwrap();

    assert_cmd::Command::cargo_bin("bic")
        .unwrap()
        .env("BIC_LOCK_PATH", &lock)
        .env("BIC_LOCK_TIMEOUT_MS", "200")
        .args(["compress", "--target", "500k", "--"])
        .arg(fixture("screenshot.png"))
        .assert()
        .code(3);
}
