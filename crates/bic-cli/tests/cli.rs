use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../bic-core/tests/fixtures")
        .join(name)
}

#[test]
fn exit_code_4_when_every_file_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    // `photo.jpg` is reachable at 10kb (7,889 B); the PNG fixture's floor is
    // 10,130 B, so it is genuinely unreachable at that target.
    let f = dir.path().join("big.png");
    std::fs::copy(fixture("screenshot.png"), &f).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bic"))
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
fn json_mode_emits_a_parseable_report() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("photo.jpg");
    std::fs::copy(fixture("photo.jpg"), &f).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["compress", "--target", "40kb", "--json", "--"])
        .arg(&f)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let rep: bic_ipc::JobReport = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rep.schema, 1);
    assert!(rep.files[0].reached);
}
