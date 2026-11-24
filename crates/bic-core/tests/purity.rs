#[test]
fn core_has_no_platform_branches() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
    assert!(!src.contains("cfg(windows)"));
    assert!(!src.contains("cfg(unix)"));
}
