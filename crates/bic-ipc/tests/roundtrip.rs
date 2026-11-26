use bic_ipc::*;

#[test]
fn request_roundtrips_through_json() {
    let r = Request {
        schema: SCHEMA,
        action: Action::Preset,
        target_bytes: 512_000,
        policy: PolicyChoice::Auto,
        origin: Origin::WinShell,
        paths: vec!["C:\\Users\\me\\transcript.pdf".into()],
        show_custom_ui: false,
    };
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"action\":\"preset\""));
    assert!(json.contains("\"target_bytes\":512000"));
    assert_eq!(
        serde_json::from_str::<Request>(&json).unwrap().paths,
        r.paths
    );
}

#[test]
fn report_roundtrips_with_warnings() {
    let rep = JobReport {
        schema: SCHEMA,
        started_at: "2026-11-23T10:00:00Z".into(),
        duration_ms: 1234,
        files: vec![FileReport {
            input: "a.pdf".into(),
            output: Some("a-compressed.pdf".into()),
            status: Status::Ok,
            in_bytes: 12_582_912,
            out_bytes: Some(491_520),
            target_bytes: 512_000,
            reached: true,
            min_achievable_bytes: Some(410_000),
            policy: Class::Document,
            params: Params {
                tier: Some(1),
                quality: Some(78),
                scale: Some(1.0),
                dpi: Some(150),
            },
            warnings: vec![Warning::SignatureInvalidated],
        }],
    };
    let json = serde_json::to_string(&rep).unwrap();
    assert!(json.contains("\"signature_invalidated\""));
    assert!(json.contains("\"policy\":\"document\""));
    assert_eq!(
        serde_json::from_str::<JobReport>(&json)
            .unwrap()
            .files
            .len(),
        1
    );
}

/// The frozen contract is the spec §8.1 *literal*, not whatever our types happen
/// to emit. A round-trip built from `Request` cannot catch a missing
/// `rename_all`, so parse the hand-written JSON verbatim.
#[test]
fn spec_8_1_request_literal_uses_snake_case() {
    let literal = r#"{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["C:\\Users\\me\\transcript.pdf"],
  "origin": "win-shell"
}"#;

    let r: Request = serde_json::from_str(literal).expect("spec §8.1 JSON must parse");
    assert_eq!(r.schema, SCHEMA);
    assert_eq!(r.action, Action::Preset);
    assert_eq!(r.policy, PolicyChoice::Auto);
    assert_eq!(r.origin, Origin::WinShell);
    assert_eq!(r.target_bytes, 512_000);

    let emitted = serde_json::to_string(&r).unwrap();
    assert!(
        emitted.contains("\"policy\":\"auto\""),
        "policy must serialize snake_case, got {emitted}"
    );
    assert!(emitted.contains("\"action\":\"preset\""));
    assert!(emitted.contains("\"origin\":\"win-shell\""));
    assert_eq!(serde_json::from_str::<Request>(&emitted).unwrap(), r);
}

/// R5 adds `show_custom_ui` additively: the frozen §8.1 literal (which has no
/// such key) must still parse and default to `false`, and an explicit `true`
/// must round-trip.
#[test]
fn missing_field_defaults_false() {
    let without = r#"{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["C:\\Users\\me\\transcript.pdf"],
  "origin": "win-shell"
}"#;
    let r: Request = serde_json::from_str(without).expect("legacy request must still parse");
    assert!(!r.show_custom_ui, "missing field must default to false");

    let with = r#"{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["C:\\Users\\me\\transcript.pdf"],
  "origin": "win-shell",
  "show_custom_ui": true
}"#;
    let r: Request = serde_json::from_str(with).expect("flagged request must parse");
    assert!(r.show_custom_ui, "explicit true must deserialize as true");
}

#[test]
fn rejects_unknown_schema_major() {
    assert!(Request::check_schema(99).is_err());
    assert!(Request::check_schema(SCHEMA).is_ok());
}
