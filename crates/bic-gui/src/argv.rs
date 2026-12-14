//! Command-line invocation forms for the GUI.
//!
//! Accepted shapes:
//!   * no arguments              — open the Custom drop window with no pre-loaded paths
//!   * `--request <file>`        — a UTF-8 JSON `bic_ipc::Request`
//!   * `--preset <target> -- <paths...>` — a parsed target plus drop paths
//!   * `<paths...>`              — bare drop paths (Custom mode)
//!
//! Paths stay as `OsString`/`PathBuf` end to end; only the request file is
//! decoded as UTF-8 JSON.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use anyhow::{anyhow, bail, Context};
use bic_ipc::{parse_target, Request, SchemaError, SCHEMA};

/// How the GUI was launched. Task 7 maps this to job options, and Task 8 uses
/// the `Custom` fields to prefill the Try harder panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    Request(Request),
    Preset {
        target: u64,
        paths: Vec<PathBuf>,
    },
    Custom {
        paths: Vec<PathBuf>,
        target: Option<u64>,
        allow_lower: bool,
    },
}

/// Parse the process arguments (without the program name).
///
/// No arguments opens the Custom drop window with nothing pre-loaded. Unknown
/// flags and malformed `--request`/`--preset` forms are errors. The caller
/// turns any error into exit code 2 *before* creating a Slint component, so a
/// malformed request never opens a window.
pub fn parse(args: &[OsString]) -> anyhow::Result<Launch> {
    if args.is_empty() {
        return Ok(Launch::Custom {
            paths: Vec::new(),
            target: None,
            allow_lower: false,
        });
    }

    match args[0].to_string_lossy().as_ref() {
        "--request" => parse_request(args),
        "--preset" => parse_preset(args),
        flag if flag.starts_with('-') => bail!("unknown flag: {flag}"),
        _ => Ok(Launch::Custom {
            paths: args.iter().map(PathBuf::from).collect(),
            target: None,
            allow_lower: false,
        }),
    }
}

fn parse_request(args: &[OsString]) -> anyhow::Result<Launch> {
    if args.len() != 2 {
        bail!("--request expects exactly one argument: a request JSON file");
    }
    let path = PathBuf::from(&args[1]);
    let bytes = std::fs::read(&path)
        .with_context(|| format!("cannot read request file {}", path.display()))?;
    let request: Request = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid request JSON in {}", path.display()))?;
    request_schema(&request)?;
    Ok(Launch::Request(request))
}

/// Frozen-schema gate: an unknown major is rejected on the headless path.
fn request_schema(request: &Request) -> anyhow::Result<()> {
    Request::check_schema(request.schema).map_err(|SchemaError(found)| {
        anyhow!("unsupported request schema {found}; expected {SCHEMA}")
    })
}

fn parse_preset(args: &[OsString]) -> anyhow::Result<Launch> {
    if args.len() < 4 {
        bail!("--preset expects <target> -- <paths...>");
    }
    if args[2].as_os_str() != OsStr::new("--") {
        bail!("--preset expects a `--` separator before paths");
    }
    let raw = args[1]
        .to_str()
        .ok_or_else(|| anyhow!("--preset target must be UTF-8"))?;
    let target = parse_target(raw)?;
    Ok(Launch::Preset {
        target,
        paths: args[3..].iter().map(PathBuf::from).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bic_ipc::{Action, Origin, PolicyChoice, SCHEMA};
    use std::ffi::OsString;
    use std::path::PathBuf;
    use tempfile::tempdir;

    fn sample_request(schema: u32, paths: Vec<PathBuf>) -> Request {
        Request {
            schema,
            action: Action::Preset,
            target_bytes: 512_000,
            policy: PolicyChoice::Auto,
            paths,
            origin: Origin::Direct,
            show_custom_ui: false,
        }
    }

    #[test]
    fn parses_preset_form() {
        // --preset 500k -- a.pdf -> Preset { target: 512000, paths: [a.pdf] }
        let args = [
            OsString::from("--preset"),
            OsString::from("500k"),
            OsString::from("--"),
            OsString::from("a.pdf"),
        ];
        match parse(&args).unwrap() {
            Launch::Preset { target, paths } => {
                assert_eq!(target, 512_000);
                assert_eq!(paths, vec![PathBuf::from("a.pdf")]);
            }
            other => panic!("expected Preset, got {other:?}"),
        }
    }

    #[test]
    fn parses_bare_paths_as_custom() {
        let args = [OsString::from("a.pdf"), OsString::from("b.png")];
        match parse(&args).unwrap() {
            Launch::Custom {
                paths,
                target,
                allow_lower,
            } => {
                assert_eq!(paths, vec![PathBuf::from("a.pdf"), PathBuf::from("b.png")]);
                assert_eq!(target, None);
                assert!(!allow_lower);
            }
            other => panic!("expected Custom, got {other:?}"),
        }
    }

    #[test]
    fn parses_request_file_and_checks_schema() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("request.json");

        // A valid Request JSON yields Launch::Request with the same paths.
        let request = sample_request(SCHEMA, vec![PathBuf::from("a.pdf")]);
        std::fs::write(&file, serde_json::to_vec(&request).unwrap()).unwrap();
        let args = [OsString::from("--request"), file.clone().into_os_string()];
        match parse(&args).unwrap() {
            Launch::Request(got) => assert_eq!(got.paths, request.paths),
            other => panic!("expected Request, got {other:?}"),
        }

        // An unknown major schema is rejected before any window is created.
        let bad = sample_request(99, vec![PathBuf::from("a.pdf")]);
        std::fs::write(&file, serde_json::to_vec(&bad).unwrap()).unwrap();
        let args = [OsString::from("--request"), file.into_os_string()];
        assert!(parse(&args).is_err());
    }

    #[test]
    fn empty_args_open_custom_with_no_paths() {
        match parse(&[]).unwrap() {
            Launch::Custom {
                paths,
                target,
                allow_lower,
            } => {
                assert!(paths.is_empty());
                assert_eq!(target, None);
                assert!(!allow_lower);
            }
            other => panic!("expected Custom, got {other:?}"),
        }
    }
}
