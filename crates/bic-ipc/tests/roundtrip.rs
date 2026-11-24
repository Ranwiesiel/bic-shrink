use bic_ipc::*;

#[test]
fn request_roundtrips_through_json() {
    let r = Request { schema: SCHEMA, action: Action::Preset, target_bytes: 512_000,
                      policy: PolicyChoice::Auto, origin: Origin::WinShell,
                      paths: vec!["C:\\Users\\me\\transcript.pdf".into()] };
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"action\":\"preset\""));
    assert!(json.contains("\"target_bytes\":512000"));
    assert_eq!(serde_json::from_str::<Request>(&json).unwrap().paths, r.paths);
}

#[test]
fn report_roundtrips_with_warnings() {
    let rep = JobReport { schema: SCHEMA, started_at: "2026-11-23T10:00:00Z".into(),
        duration_ms: 1234, files: vec![FileReport {
            input: "a.pdf".into(), output: Some("a-compressed.pdf".into()),
            status: Status::Ok, in_bytes: 12_582_912, out_bytes: Some(491_520),
            target_bytes: 512_000, reached: true, min_achievable_bytes: Some(410_000),
            policy: Class::Document,
            params: Params { tier: Some(1), quality: Some(78), scale: Some(1.0), dpi: Some(150) },
            warnings: vec![Warning::SignatureInvalidated] }] };
    let json = serde_json::to_string(&rep).unwrap();
    assert!(json.contains("\"signature_invalidated\""));
    assert!(json.contains("\"policy\":\"document\""));
    assert_eq!(serde_json::from_str::<JobReport>(&json).unwrap().files.len(), 1);
}

#[test]
fn rejects_unknown_schema_major() {
    assert!(Request::check_schema(99).is_err());
    assert!(Request::check_schema(SCHEMA).is_ok());
}
