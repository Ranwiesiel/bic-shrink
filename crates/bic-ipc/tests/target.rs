use bic_ipc::parse_target;

#[test]
fn parses_the_size_forms_people_actually_type() {
    assert_eq!(parse_target("500k").unwrap(), 512_000);
    assert_eq!(parse_target("500 KB").unwrap(), 512_000);
    assert_eq!(parse_target("1 MB").unwrap(), 1_048_576);
    assert_eq!(parse_target("1,5 MB").unwrap(), 1_572_864);
    assert_eq!(parse_target("2mb").unwrap(), 2_097_152);
    assert_eq!(parse_target("102400").unwrap(), 102_400);
    assert!(parse_target("9 KB").is_err());
    assert!(parse_target("banana").is_err());
}
