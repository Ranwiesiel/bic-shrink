use std::path::{Path, PathBuf};
use std::process::Command;

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(name)
}

fn probe(name: &str) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["probe", "--json", "--"])
        .arg(corpus(name))
        .output()
        .unwrap();
    let code = out.status.code().unwrap();
    let json = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{name}: bad JSON: {e}; stderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, json)
}

#[test]
fn probe_reports_signature_encryption_and_animation() {
    let (code, v) = probe("signed.pdf");
    assert_eq!(code, 0);
    assert_eq!(v["schema"], 1);
    assert_eq!(v["kind"], "pdf");
    assert_eq!(v["signed"], true);
    assert_eq!(v["encrypted"], false);
    assert!(v["pages"].as_u64().unwrap() >= 1);

    let (_, v) = probe("encrypted.pdf");
    assert_eq!(v["encrypted"], true);

    let (_, v) = probe("anim.webp");
    assert_eq!(v["animated"], true);

    let (_, v) = probe("photo.jpg");
    assert_eq!(v["signed"], false);
    assert_eq!(v["encrypted"], false);
    assert_eq!(v["animated"], false);
    assert_eq!(v["kind"], "jpeg");
}

#[test]
fn probe_of_missing_path_exits_two_without_json() {
    let out = Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["probe", "--json", "--"])
        .arg(corpus("does-not-exist.bin"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}
