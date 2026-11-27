use std::path::PathBuf;

/// The schema-1 request fields the shell shim is allowed to write.
#[derive(Clone)]
pub struct RequestSpec {
    pub action: &'static str,
    pub target_bytes: u64,
    pub paths: Vec<PathBuf>,
    pub show_custom_ui: bool,
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Minimal JSON string escaping: quotes, backslashes, and C0 control
/// characters. Non-ASCII (e.g. 🚀) stays as UTF-8, like serde_json.
pub fn escape_json(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let byte = c as u8;
                out.push_str("\\u00");
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
            c => out.push(c),
        }
    }
    out
}

/// Render a schema-1 request with a fixed key order. Hand-rolled so the DLL
/// never links serde; the wire contract is verified by the round-trip test.
pub fn render(spec: &RequestSpec) -> String {
    let mut out = String::with_capacity(128 + spec.paths.len() * 64);
    out.push_str("{\"schema\":1,\"action\":\"");
    out.push_str(&escape_json(spec.action));
    out.push_str("\",\"target_bytes\":");
    out.push_str(&spec.target_bytes.to_string());
    out.push_str(",\"policy\":\"auto\",\"paths\":[");
    for (index, path) in spec.paths.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&escape_json(&path.to_string_lossy()));
        out.push('"');
    }
    out.push_str("],\"origin\":\"win-shell\",\"show_custom_ui\":");
    out.push_str(if spec.show_custom_ui { "true" } else { "false" });
    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_escapes_paths() {
        let spec = RequestSpec {
            action: "preset",
            target_bytes: 1_048_576,
            paths: vec![
                PathBuf::from("C:\\My Files\\shutdown 🚀 \"quoted\"\\back\\slash.txt"),
                PathBuf::from("D:\\plain.txt"),
            ],
            show_custom_ui: false,
        };
        assert_eq!(
            render(&spec),
            r#"{"schema":1,"action":"preset","target_bytes":1048576,"policy":"auto","paths":["C:\\My Files\\shutdown 🚀 \"quoted\"\\back\\slash.txt","D:\\plain.txt"],"origin":"win-shell","show_custom_ui":false}"#
        );
    }

    #[test]
    fn custom_json_sets_flag() {
        let custom = RequestSpec {
            action: "custom",
            target_bytes: 1_048_576,
            paths: vec![PathBuf::from("C:\\in.txt")],
            show_custom_ui: true,
        };
        let preset = RequestSpec {
            action: "preset",
            target_bytes: 512_000,
            paths: vec![PathBuf::from("C:\\in.txt")],
            show_custom_ui: false,
        };
        assert!(render(&custom).ends_with("\"show_custom_ui\":true}"));
        assert!(render(&preset).ends_with("\"show_custom_ui\":false}"));
    }

    #[test]
    fn escape_json_control_chars() {
        assert_eq!(
            escape_json("a\n\r\t\u{08}\u{0c}\u{01}"),
            "a\\n\\r\\t\\b\\f\\u0001"
        );
    }

    #[test]
    fn roundtrip_through_bic_ipc() {
        let spec = RequestSpec {
            action: "custom",
            target_bytes: 1_048_576,
            paths: vec![
                PathBuf::from("C:\\My Files\\🚀 \"x\"\\y.txt"),
                PathBuf::from("D:\\plain.txt"),
            ],
            show_custom_ui: true,
        };
        let request: bic_ipc::Request =
            serde_json::from_str(&render(&spec)).expect("rendered JSON must deserialize");
        assert_eq!(bic_ipc::SCHEMA, 1);
        assert_eq!(request.schema, bic_ipc::SCHEMA);
        assert_eq!(request.action, bic_ipc::Action::Custom);
        assert_eq!(request.target_bytes, spec.target_bytes);
        assert_eq!(request.policy, bic_ipc::PolicyChoice::Auto);
        assert_eq!(request.origin, bic_ipc::Origin::WinShell);
        assert_eq!(request.paths, spec.paths);
        assert!(request.show_custom_ui);
    }
}
