//! std-only development task runner.
//!
//! `bench-cold-start` launches fresh `bic-gui` processes with `BIC_TRACE=1`,
//! parses the `frame_present` checkpoint from each child's stderr and reports
//! nearest-rank p50/p95. Development tooling only: the shipped product has no
//! network code and does not depend on this crate.

use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Number of cold-start launches used by the benchmark.
pub const LAUNCHES_DEFAULT: usize = 50;

/// Reporting target only: there is no CI assertion on this number.
pub const P50_TARGET_MS: f64 = 150.0;

const RESULTS_PATH: &str = "docs/superpowers/2026-11-25-m1-cold-start-bench.md";

/// Committed sparse-package identity values (design spec §5, token table).
/// `xtask` only selects between the pinned dev/release pairs; it never
/// generates a CLSID, so repeat registrations are reproducible.
pub const PACKAGE_NAME: &str = "BuiltInCompress";
pub const APP_ID: &str = "BuiltInCompress";
pub const EXE: &str = "bic-gui.exe";
pub const DEV_PUBLISHER: &str = "CN=Ronggo";
pub const DEV_CLSID: &str = "d6f197f4-302b-4bda-9c9b-bd6300c919d3";
pub const RELEASE_CLSID: &str = "cfe6cc55-6cc5-4b21-a486-57a490f1e122";
pub const DEV_DLL: &str = "bic-win-shell-dev.dll";
pub const RELEASE_DLL: &str = "bic-win-shell.dll";

/// The release version, single-sourced from `Cargo.toml` at compile time.
pub fn package_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// MSIX `Identity/@Version`: four numeric parts. Cargo's three-part version is
/// padded with a trailing zero; anything else is refused rather than guessed.
pub fn msix_version(package: &str) -> Option<String> {
    let parts: Vec<&str> = package.split('.').collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let all_numeric = parts
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !all_numeric {
        return None;
    }
    let mut padded = parts;
    if padded.len() == 3 {
        padded.push("0");
    }
    Some(padded.join("."))
}

/// Inno Setup has no notion of `Cargo.toml`; `version.iss` carries the package
/// version across as a preprocessor define.
pub fn render_version_iss(package: &str) -> String {
    format!("#define AppVersion \"{package}\"\n")
}

/// Committed installer version include, independent of CWD.
pub fn version_iss_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a workspace parent")
        .join("integrations/windows/installer/version.iss")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StampMode {
    Dev,
    Release,
}

impl StampMode {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "dev" => Ok(Self::Dev),
            "release" => Ok(Self::Release),
            other => Err(format!(
                "invalid --mode value `{other}`; expected dev or release"
            )),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct StampArgs {
    pub mode: StampMode,
    pub out: PathBuf,
    pub publisher: String,
}

/// Strict parsing: unknown flags, duplicates and missing values are errors.
pub fn parse_stamp_args(args: &[String]) -> Result<StampArgs, String> {
    let mut mode = None;
    let mut out = None;
    let mut publisher = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if !matches!(flag, "--mode" | "--out" | "--publisher") {
            return Err(format!(
                "unexpected argument or flag `{flag}`; expected --mode dev|release --out PATH [--publisher SUBJECT]"
            ));
        }
        let already_set = match flag {
            "--mode" => mode.is_some(),
            "--out" => out.is_some(),
            "--publisher" => publisher.is_some(),
            _ => unreachable!(),
        };
        if already_set {
            return Err(format!("duplicate {flag}"));
        }
        i += 1;
        let value = args
            .get(i)
            .ok_or_else(|| format!("{flag} expects a value"))?;
        if value.starts_with("--") {
            return Err(format!("{flag} expects a value, got flag `{value}`"));
        }
        match flag {
            "--mode" => mode = Some(StampMode::parse(value)?),
            "--out" => out = Some(PathBuf::from(value)),
            "--publisher" => publisher = Some(value.clone()),
            _ => unreachable!(),
        }
        i += 1;
    }
    Ok(StampArgs {
        mode: mode.ok_or("--mode is required (dev|release)")?,
        out: out.ok_or("--out is required")?,
        // Release certificates are deferred (R2); callers pass the real
        // Subject with --publisher. The placeholder keeps the command usable.
        publisher: publisher.unwrap_or_else(|| DEV_PUBLISHER.to_owned()),
    })
}

/// Absolute path of the committed manifest template, independent of CWD.
pub fn manifest_template_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a workspace parent")
        .join("integrations/windows/AppxManifest.xml.template")
}

/// Replace every §5 token and refuse to write a partially stamped manifest.
pub fn stamp_manifest(template: &str, args: &StampArgs) -> Result<String, String> {
    let (clsid, dll) = match args.mode {
        StampMode::Dev => (DEV_CLSID, DEV_DLL),
        StampMode::Release => (RELEASE_CLSID, RELEASE_DLL),
    };
    let package = package_version();
    let version = msix_version(package)
        .ok_or_else(|| format!("Cargo version `{package}` is not a valid MSIX version"))?;
    let mut stamped = template.to_owned();
    for (token, value) in [
        ("@PUBLISHER@", args.publisher.as_str()),
        ("@VERSION@", version.as_str()),
        ("@APP_ID@", APP_ID),
        ("@CLSID@", clsid),
        ("@DLL@", dll),
        ("@EXE@", EXE),
    ] {
        stamped = stamped.replace(token, value);
    }
    if let Some(start) = stamped.find('@') {
        let tail = &stamped[start + 1..];
        let end = tail
            .find('@')
            .ok_or_else(|| "unclosed @ token in manifest template".to_owned())?;
        return Err(format!("unsubstituted manifest token: @{}@", &tail[..end]));
    }
    Ok(stamped)
}

pub fn run_stamp(args: &[String]) -> Result<(), String> {
    let args = parse_stamp_args(args)?;
    if args.mode == StampMode::Release && args.publisher == DEV_PUBLISHER {
        eprintln!(
            "stamp-manifest: release mode is using the dev publisher placeholder; pass --publisher <release certificate Subject>"
        );
    }
    let template = fs::read_to_string(manifest_template_path())
        .map_err(|err| format!("cannot read manifest template: {err}"))?;
    let stamped = stamp_manifest(&template, &args)?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create output directory {}: {err}", parent.display()))?;
    }
    fs::write(&args.out, stamped)
        .map_err(|err| format!("cannot write {}: {err}", args.out.display()))?;
    println!("stamp-manifest: wrote {}", args.out.display());
    Ok(())
}

/// Strict parsing: `--out PATH` only, defaulting to the committed include.
pub fn parse_release_version_args(args: &[String]) -> Result<PathBuf, String> {
    let mut out = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag != "--out" {
            return Err(format!(
                "unexpected argument or flag `{flag}`; expected --out PATH"
            ));
        }
        if out.is_some() {
            return Err("duplicate --out".to_owned());
        }
        i += 1;
        let value = args
            .get(i)
            .ok_or_else(|| "--out expects a value".to_owned())?;
        if value.starts_with("--") {
            return Err(format!("--out expects a value, got flag `{value}`"));
        }
        out = Some(PathBuf::from(value));
        i += 1;
    }
    Ok(out.unwrap_or_else(version_iss_path))
}

pub fn run_release_version(args: &[String]) -> Result<(), String> {
    let out = parse_release_version_args(args)?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create output directory {}: {err}", parent.display()))?;
    }
    fs::write(&out, render_version_iss(package_version()))
        .map_err(|err| format!("cannot write {}: {err}", out.display()))?;
    println!("release-version: wrote {}", out.display());
    Ok(())
}

/// Committed signer identity, independent of CWD.
pub fn expected_signer_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a workspace parent")
        .join("integrations/windows/expected-signer.txt")
}

/// Committed changelog, independent of CWD.
pub fn changelog_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a workspace parent")
        .join("CHANGELOG.md")
}

/// Compare the Cargo package version against the installer include and an
/// optional release tag. Returns one human-readable error per mismatch, each
/// naming the surface that disagreed.
pub fn check_versions(cargo: &str, iss: &str, tag: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();
    if cargo != iss {
        errors.push(format!(
            "version mismatch: Cargo.toml has {cargo} but version.iss has {iss}"
        ));
    }
    if let Some(tag) = tag {
        let tag_version = tag.strip_prefix('v').unwrap_or(tag);
        if cargo != tag_version {
            errors.push(format!(
                "version mismatch: tag {tag} does not match Cargo.toml version {cargo}"
            ));
        }
    }
    errors
}

/// Scan text for dev/stale artifact markers that must never ship.
///
/// Matches specific markers rather than a bare version string: the staged
/// THIRD-PARTY-NOTICES.txt legitimately lists third-party crates at `0.1.0`.
/// Matching is case-insensitive so a differently-cased stale name cannot slip
/// through.
pub fn scan_text_for_forbidden(text: &str) -> Vec<String> {
    const FORBIDDEN: &[&str] = &[
        "bic-win-shell-0.1.0",
        "version=\"0.1.0",
        "dev1",
        "trust-dev-cert",
        "d6f197f4",
    ];
    let lower = text.to_lowercase();
    FORBIDDEN
        .iter()
        .filter(|needle| lower.contains(*needle))
        .map(|needle| format!("forbidden artifact token: {needle}"))
        .collect()
}

/// Extract the body of a `## [X.Y.Z]` changelog section for `tag` (`v` prefix
/// optional). Returns the trimmed body (with a trailing newline) or `None` when
/// the section is absent.
pub fn changelog_extract(text: &str, tag: &str) -> Option<String> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let header = format!("## [{version}]");
    let mut lines = text.lines();
    let mut found = false;
    for line in lines.by_ref() {
        if line.starts_with(&header) {
            found = true;
            break;
        }
    }
    if !found {
        return None;
    }
    let mut body = String::new();
    for line in lines {
        if line.starts_with("## [") {
            break;
        }
        body.push_str(line);
        body.push('\n');
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{trimmed}\n"))
    }
}

/// Parse `#define AppVersion "X.Y.Z"` from a version.iss file.
pub fn parse_version_iss_value(text: &str) -> Result<String, String> {
    const PREFIX: &str = "#define AppVersion \"";
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(PREFIX) {
            let value = rest
                .strip_suffix('"')
                .ok_or_else(|| "version.iss AppVersion value is not quoted".to_owned())?;
            if value.is_empty() {
                return Err("version.iss AppVersion value is empty".to_owned());
            }
            return Ok(value.to_owned());
        }
    }
    Err("version.iss is missing `#define AppVersion \"...\"`".to_owned())
}

/// Parse the `subject=...` line from the expected-signer file.
pub fn parse_expected_signer_subject(text: &str) -> Result<String, String> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("subject=") {
            let value = value.trim();
            if value.is_empty() {
                return Err("expected-signer.txt subject is empty".to_owned());
            }
            return Ok(value.to_owned());
        }
    }
    Err("expected-signer.txt is missing a subject= line".to_owned())
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReleaseCheckArgs {
    pub tag: Option<String>,
    pub staged: Option<PathBuf>,
    pub consistency_only: bool,
}

/// Strict parsing for `release-check`.
pub fn parse_release_check_args(args: &[String]) -> Result<ReleaseCheckArgs, String> {
    let mut tag = None;
    let mut staged = None;
    let mut consistency_only = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--consistency-only" => {
                if consistency_only {
                    return Err("duplicate --consistency-only".to_owned());
                }
                consistency_only = true;
            }
            "--tag" => {
                if tag.is_some() {
                    return Err("duplicate --tag".to_owned());
                }
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "--tag expects a value".to_owned())?;
                if value.starts_with("--") {
                    return Err(format!("--tag expects a value, got flag `{value}`"));
                }
                tag = Some(value.clone());
            }
            "--staged" => {
                if staged.is_some() {
                    return Err("duplicate --staged".to_owned());
                }
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "--staged expects a value".to_owned())?;
                if value.starts_with("--") {
                    return Err(format!("--staged expects a value, got flag `{value}`"));
                }
                staged = Some(PathBuf::from(value));
            }
            other => {
                return Err(format!(
                    "unexpected argument or flag `{other}`; expected --tag TAG, --staged DIR, or --consistency-only"
                ));
            }
        }
        i += 1;
    }
    Ok(ReleaseCheckArgs {
        tag,
        staged,
        consistency_only,
    })
}

fn scan_staged_dir(dir: &Path) -> Result<Vec<String>, String> {
    let mut hits = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(&current)
            .map_err(|err| format!("cannot read staged directory {}: {err}", current.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("cannot read staged entry: {err}"))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|err| format!("cannot stat {}: {err}", path.display()))?;
            if file_type.is_dir() {
                stack.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            // Scan the file name and, for text-like files, the contents.
            let name = path.to_string_lossy();
            for hit in scan_text_for_forbidden(&name) {
                hits.push(format!("{}: {hit}", path.display()));
            }
            // Read as bytes; scan lossy UTF-8 text for tokens. Binary files that
            // don't contain the tokens as UTF-8 won't match, but our staged
            // manifests/configs are text and names are always scanned.
            // Fail closed: an unreadable staged file is reported, never skipped.
            match fs::read(&path) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    for hit in scan_text_for_forbidden(&text) {
                        let msg = format!("{}: {hit}", path.display());
                        if !hits.contains(&msg) {
                            hits.push(msg);
                        }
                    }
                }
                Err(err) => hits.push(format!(
                    "{}: cannot read staged file: {err}",
                    path.display()
                )),
            }
        }
    }
    hits.sort();
    Ok(hits)
}

pub fn run_release_check(args: &[String]) -> Result<(), String> {
    let args = parse_release_check_args(args)?;
    let mut errors = Vec::new();

    let iss_text = fs::read_to_string(version_iss_path())
        .map_err(|err| format!("cannot read version.iss: {err}"))?;
    let iss_version = parse_version_iss_value(&iss_text)?;
    errors.extend(check_versions(
        package_version(),
        &iss_version,
        args.tag.as_deref(),
    ));

    let signer_text = fs::read_to_string(expected_signer_path())
        .map_err(|err| format!("cannot read expected-signer.txt: {err}"))?;
    match parse_expected_signer_subject(&signer_text) {
        Ok(subject) if subject == "CN=Ronggo" => {}
        Ok(subject) => errors.push(format!(
            "signer mismatch: expected-signer.txt subject is {subject}, expected CN=Ronggo"
        )),
        Err(err) => errors.push(err),
    }

    if let Some(staged) = args.staged.as_ref() {
        if !args.consistency_only {
            if !staged.is_dir() {
                errors.push(format!(
                    "staged directory does not exist: {}",
                    staged.display()
                ));
            } else {
                errors.extend(scan_staged_dir(staged)?);
            }
        }
    }

    if errors.is_empty() {
        println!("release-check: ok");
        Ok(())
    } else {
        for err in &errors {
            eprintln!("release-check: {err}");
        }
        Err(format!("release-check: {} error(s)", errors.len()))
    }
}

pub fn run_changelog_extract(args: &[String]) -> Result<(), String> {
    let tag = args
        .first()
        .ok_or_else(|| "changelog-extract expects a tag argument (e.g. v1.0.0)".to_owned())?;
    if args.len() != 1 {
        return Err("changelog-extract expects exactly one tag argument".to_owned());
    }
    let path = changelog_path();
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read CHANGELOG.md at {}: {err}", path.display()))?;
    match changelog_extract(&text, tag) {
        Some(body) => {
            print!("{body}");
            Ok(())
        }
        None => Err(format!("changelog section not found for tag {tag}")),
    }
}

/// Win32 side-by-side identity resource embedded in `bic-gui.exe` as
/// resource 1 / RT_MANIFEST. This is deliberately NOT an Appx `<Package>`
/// manifest: `stamp-manifest` produces the package identity, this command
/// produces the `<assembly><msix>` resource that makes the GUI process carry
/// that identity (MS Learn error 0x80073D54 otherwise).
pub const SIDEBYSIDE_IDENTITY_TEMPLATE: &str = "\
<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<assembly manifestVersion=\"1.0\" xmlns=\"urn:schemas-microsoft-com:asm.v1\">\n\
  <msix xmlns=\"urn:schemas-microsoft-com:msix.v1\"\n\
        publisher=\"@IDENTITY_PUBLISHER@\"\n\
        packageName=\"@IDENTITY_PACKAGE@\"\n\
        applicationId=\"@IDENTITY_APPLICATION@\" />\n\
</assembly>\n";

#[derive(Debug, PartialEq, Eq)]
pub struct StampIdentityArgs {
    pub out: PathBuf,
    pub publisher: String,
    pub package: String,
    pub application: String,
}

/// Escape attribute values so a certificate Subject containing XML metacharacters
/// cannot break the generated resource. Unlike `stamp_manifest`, a plain `@` in a
/// Subject (e.g. `user@host`) is left alone.
fn escape_xml_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Strict parsing: `--publisher` is mandatory for the release identity, while
/// package/application defaults are the pinned spec §5 values.
pub fn parse_stamp_identity_args(args: &[String]) -> Result<StampIdentityArgs, String> {
    let mut out = None;
    let mut publisher = None;
    let mut package = None;
    let mut application = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if !matches!(
            flag,
            "--out" | "--publisher" | "--package" | "--application"
        ) {
            return Err(format!(
                "unexpected argument or flag `{flag}`; expected --out PATH --publisher SUBJECT [--package NAME --application ID]"
            ));
        }
        let already_set = match flag {
            "--out" => out.is_some(),
            "--publisher" => publisher.is_some(),
            "--package" => package.is_some(),
            "--application" => application.is_some(),
            _ => unreachable!(),
        };
        if already_set {
            return Err(format!("duplicate {flag}"));
        }
        i += 1;
        let value = args
            .get(i)
            .ok_or_else(|| format!("{flag} expects a value"))?;
        if value.starts_with("--") {
            return Err(format!("{flag} expects a value, got flag `{value}`"));
        }
        match flag {
            "--out" => out = Some(PathBuf::from(value)),
            "--publisher" => publisher = Some(value.clone()),
            "--package" => package = Some(value.clone()),
            "--application" => application = Some(value.clone()),
            _ => unreachable!(),
        }
        i += 1;
    }
    let publisher = publisher.ok_or("--publisher is required (release certificate Subject)")?;
    if publisher.trim().is_empty() {
        return Err("--publisher must not be empty".to_owned());
    }
    Ok(StampIdentityArgs {
        out: out.ok_or("--out is required")?,
        publisher,
        package: package.unwrap_or_else(|| PACKAGE_NAME.to_owned()),
        application: application.unwrap_or_else(|| APP_ID.to_owned()),
    })
}

/// Stamped `<assembly><msix>` resource. Only the known tokens are replaced;
/// an `@` in a certificate Subject is data, not an unstamped token.
pub fn stamp_msix_identity(args: &StampIdentityArgs) -> Result<String, String> {
    if args.package.trim().is_empty() || args.application.trim().is_empty() {
        return Err("package/application IDs must not be empty".to_owned());
    }
    let mut stamped = SIDEBYSIDE_IDENTITY_TEMPLATE.to_owned();
    for (token, value) in [
        ("@IDENTITY_PUBLISHER@", args.publisher.as_str()),
        ("@IDENTITY_PACKAGE@", args.package.as_str()),
        ("@IDENTITY_APPLICATION@", args.application.as_str()),
    ] {
        stamped = stamped.replace(token, &escape_xml_attribute(value));
    }
    if stamped.contains("@IDENTITY_") {
        return Err("unsubstituted identity token in side-by-side manifest".to_owned());
    }
    Ok(stamped)
}

pub fn run_stamp_identity(args: &[String]) -> Result<(), String> {
    let args = parse_stamp_identity_args(args)?;
    let stamped = stamp_msix_identity(&args)?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create output directory {}: {err}", parent.display()))?;
    }
    fs::write(&args.out, stamped)
        .map_err(|err| format!("cannot write {}: {err}", args.out.display()))?;
    println!("stamp-msix-identity: wrote {}", args.out.display());
    Ok(())
}

/// Minimal fixed request: Custom mode with no paths, so the GUI presents its
/// first frame without starting any engine work.
const REQUEST_JSON: &str = r#"{"schema":1,"action":"custom","target_bytes":512000,"policy":"auto","paths":[],"origin":"direct"}"#;

/// Nearest-rank percentile of an already sorted slice (`p` in `(0, 1]`).
///
/// Uses `idx = ceil(p * n) - 1`, clamped to `[0, n - 1]`; an empty slice
/// yields `0`.
pub fn percentile_nearest_rank(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (p * sorted.len() as f64).ceil() as isize - 1;
    let idx = rank.clamp(0, sorted.len() as isize - 1) as usize;
    sorted[idx]
}

/// Extract the frame-present timestamp from a child's `BIC_TRACE` stderr.
///
/// Looks for `BIC_TRACE frame_present <n>us` and returns `<n>` in microseconds.
pub fn parse_frame_micros(stderr: &str) -> Option<u64> {
    const PREFIX: &str = "BIC_TRACE frame_present ";
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix(PREFIX) {
            if let Some(micros) = rest.strip_suffix("us") {
                if let Ok(value) = micros.trim().parse::<u64>() {
                    return Some(value);
                }
            }
        }
    }
    None
}

/// Test seam: one injected stderr string stands in for one child's output.
/// A missing checkpoint is a broken sample, so it panics rather than being
/// silently dropped.
pub fn bench_with<F: FnMut() -> String>(launches: usize, mut stderr: F) -> Vec<u64> {
    (0..launches)
        .map(|_| parse_frame_micros(&stderr()).expect("stderr has no BIC_TRACE frame_present line"))
        .collect()
}

/// Spawn one fresh process and capture stderr through the first
/// `frame_present` line. The GUI keeps its event loop alive after that
/// checkpoint, so the child is stopped and reaped before returning.
fn spawn_capture(binary: &Path, request: &Path) -> io::Result<String> {
    let mut child = Command::new(binary)
        .env("BIC_TRACE", "1")
        .arg("--request")
        .arg(request)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("cannot spawn {}: {err}", binary.display()),
            )
        })?;

    let mut captured = String::new();
    let stderr = child.stderr.take().expect("stderr was piped");
    for line in BufReader::new(stderr).lines() {
        let line = line?;
        let present = parse_frame_micros(&line).is_some();
        captured.push_str(&line);
        captured.push('\n');
        if present {
            break;
        }
    }
    // `frame_present` fires 1 ms after `frame_submit`; the window then stays
    // open. Stop the child so 50 launches do not leave 50 windows behind.
    let _ = child.kill();
    let _ = child.wait();
    Ok(captured)
}

/// Real-process counterpart of `bench_with`: one fresh launch per sample.
/// A launch without the checkpoint is an error, never a dropped sample.
pub fn bench(launches: usize, binary: &Path, request: &Path) -> io::Result<Vec<u64>> {
    let mut samples = Vec::with_capacity(launches);
    for launch in 1..=launches {
        let stderr = spawn_capture(binary, request)?;
        let micros = parse_frame_micros(&stderr).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("launch {launch}: no BIC_TRACE frame_present line in child stderr"),
            )
        })?;
        samples.push(micros);
    }
    Ok(samples)
}

fn print_help() {
    println!("xtask - std-only development tasks");
    println!();
    println!("USAGE:");
    println!("    cargo xtask <COMMAND> [OPTIONS]");
    println!();
    println!("COMMANDS:");
    println!("    bench-cold-start    Measure cold start across {LAUNCHES_DEFAULT} fresh launches");
    println!("      --launches N      Number of launches (default {LAUNCHES_DEFAULT})");
    println!("      --binary PATH     GUI executable to launch");
    println!("    stamp-manifest      Stamp the sparse Appx manifest template");
    println!("      --mode dev|release  Select the committed CLSID/DLL pair");
    println!("      --out PATH        Destination XML file");
    println!("      --publisher SUB   Override Identity/@Publisher (default {DEV_PUBLISHER})");
    println!("    stamp-msix-identity Stamp the GUI's <assembly><msix> identity resource");
    println!("      --out PATH        Destination .manifest file (keep outside staging\\)");
    println!("      --publisher SUB   Release certificate Subject (required)");
    println!("      --package NAME    Package name (default {PACKAGE_NAME})");
    println!("      --application ID  Application Id (default {APP_ID})");
    println!("    release-version     Write the installer version include from Cargo.toml");
    println!("      --out PATH        Destination .iss file (default integrations/windows/installer/version.iss)");
    println!("    release-check       Verify release version/identity/artifact consistency");
    println!("      --tag TAG         Expected release tag (e.g. v1.0.0)");
    println!("      --staged DIR      Scan staged release artifacts for dev/forbidden tokens");
    println!("      --consistency-only  Skip staged scan (version + signer checks only)");
    println!("    changelog-extract   Print the changelog section for a release tag");
    println!("      TAG               Release tag (e.g. v1.0.0)");
    println!("    --help              Print this help");
}

struct BenchArgs {
    launches: usize,
    binary: PathBuf,
}

/// Strict parsing: anything other than the two known options is an error.
fn parse_bench_args(args: &[String]) -> Result<BenchArgs, String> {
    let mut launches = LAUNCHES_DEFAULT;
    let mut binary = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--launches" => {
                i += 1;
                let value = args.get(i).ok_or("--launches expects a positive integer")?;
                launches = value
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --launches value: {value}"))?;
                if launches == 0 {
                    return Err("--launches must be at least 1".to_string());
                }
            }
            "--binary" => {
                i += 1;
                let value = args.get(i).ok_or("--binary expects a path")?;
                binary = Some(PathBuf::from(value));
            }
            other => {
                return Err(format!(
                    "unexpected argument or flag `{other}`; expected --launches N or --binary PATH"
                ));
            }
        }
        i += 1;
    }
    Ok(BenchArgs {
        launches,
        binary: binary.unwrap_or_else(|| {
            PathBuf::from(format!("target/release/bic-gui{}", env::consts::EXE_SUFFIX))
        }),
    })
}

fn run_bench(args: &[String]) -> Result<(), String> {
    let args = parse_bench_args(args)?;
    if !args.binary.is_file() {
        return Err(format!("binary not found: {}", args.binary.display()));
    }

    let fixture = env::temp_dir().join(format!("bic-bench-request-{}.json", std::process::id()));
    fs::write(&fixture, REQUEST_JSON)
        .map_err(|err| format!("cannot write request fixture: {err}"))?;

    let raw = bench(args.launches, &args.binary, &fixture)
        .map_err(|err| format!("bench failed: {err}"))?;
    let _ = fs::remove_file(&fixture);

    let mut sorted = raw.clone();
    sorted.sort_unstable();
    let p50 = percentile_nearest_rank(&sorted, 0.50);
    let p95 = percentile_nearest_rank(&sorted, 0.95);

    println!(
        "bench-cold-start: {} fresh launches of {}",
        raw.len(),
        args.binary.display()
    );
    println!("p50: {} ms ({} us)", millis(p50), p50);
    println!("p95: {} ms ({} us)", millis(p95), p95);
    let delta = p50 as f64 / 1000.0 - P50_TARGET_MS;
    println!(
        "target p50: {:.0} ms; delta (p50 - target): {:+.3} ms",
        P50_TARGET_MS, delta
    );
    println!("measurement-only: no CI gate; command succeeds regardless of the delta");

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a workspace parent");
    let out = root.join(RESULTS_PATH);
    let report = render_report(&raw, p50, p95, &args.binary);
    fs::create_dir_all(out.parent().expect("results path has a parent directory"))
        .map_err(|err| format!("cannot create results directory: {err}"))?;
    fs::write(&out, report).map_err(|err| format!("cannot write results file: {err}"))?;
    println!("wrote {}", out.display());
    Ok(())
}

fn millis(micros: u64) -> String {
    format!("{:.3}", micros as f64 / 1000.0)
}

fn render_report(raw: &[u64], p50: u64, p95: u64, binary: &Path) -> String {
    let delta = p50 as f64 / 1000.0 - P50_TARGET_MS;
    let mut out = String::new();
    out.push_str("# M1 GUI cold-start benchmark\n\n");
    out.push_str(&format!("Generated: {} (UTC)\n\n", utc_stamp()));
    out.push_str(&format!(
        "Command: `cargo xtask bench-cold-start --launches {} --binary {}`\n\n",
        raw.len(),
        binary.display()
    ));

    out.push_str("## Environment\n\n");
    out.push_str("| Field | Value |\n| --- | --- |\n");
    for (field, value) in environment_rows() {
        out.push_str(&format!("| {field} | {} |\n", escape_md(&value)));
    }
    out.push_str("\n`rustc -Vv`:\n\n```\n");
    out.push_str(&command_output("rustc", &["-Vv"]));
    out.push_str("\n```\n\n");

    out.push_str("## Method\n\n");
    out.push_str("- Each sample is a fresh `bic-gui` process launched with `BIC_TRACE=1` and a fixed minimal `--request` JSON (`\"action\":\"custom\"`, no paths), so no engine job competes with first-frame timing.\n");
    out.push_str("- The launcher parses `BIC_TRACE frame_present <n>us` from the child's stderr and stops the child at that checkpoint; a missing line is an error, never a dropped sample.\n");
    out.push_str("- p50/p95 are nearest-rank percentiles (`ceil(p*n) - 1`) over sorted samples; reported values are milliseconds.\n");
    out.push_str("- **“Cold” means a fresh process launch.** Page-cache state is recorded as-was and **not flushed**: invalidating caches requires elevated privileges on Windows. The timer starts at the top of `main()`, so loader work before `main()` is outside the measurement.\n");
    out.push_str("- **Frame-present caveat (Task 4 ruling):** `frame_present` is emitted by a 1 ms single-shot timer started at `frame_submit`; Slint 1.19.1 has no post-present hook. Values can therefore be up to one frame earlier than true compositor present; read p50 with that offset in mind.\n");
    out.push_str("- No CI gate: the 150 ms p50 target is printed with its delta but does not fail the command.\n\n");

    out.push_str("## Results\n\n");
    out.push_str("| Metric | Value |\n| --- | --- |\n");
    out.push_str(&format!("| Launches | {} |\n", raw.len()));
    out.push_str(&format!("| p50 | {} ms ({} us) |\n", millis(p50), p50));
    out.push_str(&format!("| p95 | {} ms ({} us) |\n", millis(p95), p95));
    out.push_str(&format!("| Target p50 | {:.0} ms |\n", P50_TARGET_MS));
    out.push_str(&format!("| Delta (p50 - target) | {:+.3} ms |\n", delta));
    out.push_str("| Gate | measurement-only; no pass/fail assertion |\n\n");

    out.push_str("| Launch | `frame_present` (us) | ms |\n| ---: | ---: | ---: |\n");
    for (index, sample) in raw.iter().enumerate() {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            index + 1,
            sample,
            millis(*sample)
        ));
    }
    out
}

fn environment_rows() -> Vec<(&'static str, String)> {
    vec![
        (
            "CPU",
            env_or(
                "PROCESSOR_IDENTIFIER",
                env_or("PROCESSOR_ARCHITECTURE", "unknown"),
            ),
        ),
        (
            "Logical processors",
            env_or("NUMBER_OF_PROCESSORS", "unknown"),
        ),
        (
            "OS / arch",
            format!("{} / {}", env::consts::OS, env::consts::ARCH),
        ),
        ("OS version", os_version()),
        ("rustc", command_output("rustc", &["--version"])),
        ("cargo", command_output("cargo", &["--version"])),
    ]
}

fn env_or(name: &str, fallback: impl Into<String>) -> String {
    env::var(name).unwrap_or_else(|_| fallback.into())
}

fn os_version() -> String {
    #[cfg(windows)]
    {
        command_output("cmd", &["/c", "ver"])
    }
    #[cfg(not(windows))]
    {
        command_output("uname", &["-a"])
    }
}

fn command_output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            let text = text.trim();
            if text.is_empty() {
                String::from_utf8_lossy(&out.stderr).trim().to_string()
            } else {
                text.to_string()
            }
        })
        .unwrap_or_else(|| "unavailable".to_string())
}

fn escape_md(value: &str) -> String {
    value
        .replace('|', "\\|")
        .replace('\r', "")
        .replace('\n', "<br>")
}

/// UTC date/time from the system clock, without a date/time dependency.
fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let seconds_of_day = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days, valid for the Unix epoch onwards.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60
    )
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match args.first().map(String::as_str) {
        Some("bench-cold-start") => {
            if let Err(err) = run_bench(&args[1..]) {
                eprintln!("bench-cold-start: {err}");
                std::process::exit(2);
            }
        }
        Some("stamp-manifest") => {
            if let Err(err) = run_stamp(&args[1..]) {
                eprintln!("stamp-manifest: {err}");
                std::process::exit(2);
            }
        }
        Some("stamp-msix-identity") => {
            if let Err(err) = run_stamp_identity(&args[1..]) {
                eprintln!("stamp-msix-identity: {err}");
                std::process::exit(2);
            }
        }
        Some("release-version") => {
            if let Err(err) = run_release_version(&args[1..]) {
                eprintln!("release-version: {err}");
                std::process::exit(2);
            }
        }
        Some("release-check") => {
            if let Err(err) = run_release_check(&args[1..]) {
                eprintln!("{err}");
                std::process::exit(2);
            }
        }
        Some("changelog-extract") => {
            if let Err(err) = run_changelog_extract(&args[1..]) {
                eprintln!("changelog-extract: {err}");
                std::process::exit(2);
            }
        }
        Some("--help") | Some("-h") | None => print_help(),
        Some(other) => {
            eprintln!("unknown command: `{other}`");
            print_help();
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msix_version_pads_three_part_input() {
        assert_eq!(msix_version("1.0.0").as_deref(), Some("1.0.0.0"));
    }

    #[test]
    fn msix_version_keeps_four_part_input() {
        assert_eq!(msix_version("1.0.0.1").as_deref(), Some("1.0.0.1"));
    }

    #[test]
    fn msix_version_rejects_non_numeric_parts() {
        assert_eq!(msix_version("1.0"), None);
        assert_eq!(msix_version("1.0.x"), None);
    }

    #[test]
    fn version_iss_pins_the_package_version() {
        assert_eq!(
            render_version_iss("1.0.0"),
            "#define AppVersion \"1.0.0\"\n"
        );
    }

    #[test]
    fn release_version_args_default_to_the_committed_include() {
        assert_eq!(parse_release_version_args(&[]), Ok(version_iss_path()));
        assert_eq!(
            parse_release_version_args(&["--out".into(), "x.iss".into()]),
            Ok(PathBuf::from("x.iss"))
        );
        assert!(parse_release_version_args(&["--bogus".into()]).is_err());
        assert!(parse_release_version_args(&["--out".into()]).is_err());
        assert!(parse_release_version_args(&["--out".into(), "--out".into()]).is_err());
    }

    #[test]
    fn nearest_rank_percentiles() {
        let s = [10, 20, 30, 40, 50];
        assert_eq!(percentile_nearest_rank(&s, 0.50), 30);
        assert_eq!(percentile_nearest_rank(&s, 0.95), 50);
        assert_eq!(percentile_nearest_rank(&[], 0.5), 0);
    }

    #[test]
    fn parses_frame_present_line() {
        let s = "BIC_TRACE main 0us\nBIC_TRACE frame_present 12345us\n";
        assert_eq!(parse_frame_micros(s), Some(12345));
        assert_eq!(parse_frame_micros("nothing"), None);
    }

    #[test]
    fn bench_reports_one_sample_per_launch() {
        let samples = bench_with(3, || "BIC_TRACE frame_present 12345us\n".to_string());
        assert_eq!(samples, vec![12345, 12345, 12345]);
    }

    #[test]
    fn stamped_manifest_has_no_tokens() {
        let out = env::temp_dir().join(format!(
            "bic-stamped-manifest-test-{}.xml",
            std::process::id()
        ));
        let out_arg = out.to_string_lossy().into_owned();
        run_stamp(&[
            "--mode".to_owned(),
            "dev".to_owned(),
            "--out".to_owned(),
            out_arg,
        ])
        .expect("stamp-manifest dev must succeed");
        let stamped = fs::read_to_string(&out).expect("stamped manifest must be readable");
        let _ = fs::remove_file(&out);

        let rest = stamped.as_str();
        if let Some(start) = rest.find('@') {
            let tail = &rest[start + 1..];
            let end = tail
                .find('@')
                .expect("unclosed @token@ in stamped manifest");
            panic!("unsubstituted token: @{}@", &tail[..end]);
        }

        for expected in [
            "Publisher=\"CN=Ronggo\"",
            "Version=\"1.0.0.0\"",
            "Id=\"BuiltInCompress\"",
            "d6f197f4-302b-4bda-9c9b-bd6300c919d3",
            "bic-win-shell-dev.dll",
            "Verb Id=\"bicRoot\" Clsid=\"d6f197f4-302b-4bda-9c9b-bd6300c919d3\"",
            "ProcessorArchitecture=\"x64\"",
        ] {
            assert!(
                stamped.contains(expected),
                "stamped manifest is missing {expected}"
            );
        }
        assert!(
            !stamped.contains("neutral"),
            "stamped manifest must not contain neutral architecture"
        );
    }

    #[test]
    fn release_stamp_uses_stable_clsid_dll_and_publisher_override() {
        let template = fs::read_to_string(manifest_template_path()).expect("template exists");
        let args = parse_stamp_args(&[
            "--mode".to_owned(),
            "release".to_owned(),
            "--out".to_owned(),
            "release.xml".to_owned(),
            "--publisher".to_owned(),
            "CN=Release Cert".to_owned(),
        ])
        .expect("release args parse");
        let stamped = stamp_manifest(&template, &args).expect("release stamp succeeds");
        assert!(stamped.contains("Publisher=\"CN=Release Cert\""));
        assert!(stamped.contains(RELEASE_CLSID));
        assert!(stamped.contains(RELEASE_DLL));
        assert!(!stamped.contains(DEV_CLSID));
        assert!(!stamped.contains(DEV_DLL));
        assert!(!stamped.contains('@'));
    }

    #[test]
    fn stamp_args_reject_bad_input() {
        assert!(parse_stamp_args(&[]).is_err());
        assert!(parse_stamp_args(&["--mode".into(), "beta".into()]).is_err());
        assert!(parse_stamp_args(&["--bogus".into()]).is_err());
        assert!(parse_stamp_args(&["--out".into(), "x.xml".into()]).is_err());
        assert!(parse_stamp_args(&[
            "--mode".into(),
            "dev".into(),
            "--out".into(),
            "x.xml".into(),
            "--extra".into(),
        ])
        .is_err());
        assert!(parse_stamp_args(&[
            "--mode".into(),
            "dev".into(),
            "--mode".into(),
            "release".into(),
        ])
        .is_err());
    }

    #[test]
    fn stamp_identity_emits_assembly_msix_with_release_ids() {
        let out = env::temp_dir().join(format!(
            "bic-stamped-identity-test-{}.manifest",
            std::process::id()
        ));
        let out_arg = out.to_string_lossy().into_owned();
        run_stamp_identity(&[
            "--out".to_owned(),
            out_arg,
            "--publisher".to_owned(),
            "CN=Release & Co".to_owned(),
        ])
        .expect("stamp-msix-identity must succeed");
        let stamped = fs::read_to_string(&out).expect("stamped identity must be readable");
        let _ = fs::remove_file(&out);

        assert!(
            !stamped.contains('@'),
            "all identity tokens must be replaced"
        );
        assert!(
            !stamped.contains("<Package"),
            "identity resource is not an Appx manifest"
        );
        for expected in [
            "<assembly manifestVersion=\"1.0\" xmlns=\"urn:schemas-microsoft-com:asm.v1\">",
            "<msix xmlns=\"urn:schemas-microsoft-com:msix.v1\"",
            "publisher=\"CN=Release &amp; Co\"",
            "packageName=\"BuiltInCompress\"",
            "applicationId=\"BuiltInCompress\"",
        ] {
            assert!(
                stamped.contains(expected),
                "identity resource is missing {expected}: {stamped}"
            );
        }
    }

    #[test]
    fn stamp_identity_respects_explicit_ids_and_at_in_subject() {
        let args = parse_stamp_identity_args(&[
            "--out".into(),
            "id.manifest".into(),
            "--publisher".into(),
            "CN=user@host".into(),
            "--package".into(),
            "OtherPackage".into(),
            "--application".into(),
            "OtherApp".into(),
        ])
        .expect("identity args parse");
        let stamped = stamp_msix_identity(&args).expect("identity stamp succeeds");
        assert!(stamped.contains("publisher=\"CN=user@host\""));
        assert!(stamped.contains("packageName=\"OtherPackage\""));
        assert!(stamped.contains("applicationId=\"OtherApp\""));
    }

    #[test]
    fn stamp_identity_args_reject_bad_input() {
        assert!(parse_stamp_identity_args(&[]).is_err());
        assert!(parse_stamp_identity_args(&["--out".into(), "x".into()]).is_err());
        assert!(parse_stamp_identity_args(&[
            "--publisher".into(),
            "".into(),
            "--out".into(),
            "x".into(),
        ])
        .is_err());
        assert!(parse_stamp_identity_args(&[
            "--publisher".into(),
            "CN=X".into(),
            "--out".into(),
            "x".into(),
            "--bogus".into(),
        ])
        .is_err());
        assert!(parse_stamp_identity_args(&[
            "--publisher".into(),
            "CN=X".into(),
            "--publisher".into(),
            "CN=Y".into(),
        ])
        .is_err());
    }

    #[test]
    fn release_check_rejects_tag_mismatch() {
        let errs = check_versions("1.0.0", "1.0.0", Some("v1.1.0"));
        assert!(errs.iter().any(|e| e.contains("tag")));
    }

    #[test]
    fn release_check_rejects_stale_installer_version() {
        let errs = check_versions("1.0.0", "0.1.0", None);
        assert!(errs.iter().any(|e| e.contains("version.iss")));
    }

    #[test]
    fn staged_scan_flags_dev_artifacts() {
        let hits = scan_text_for_forbidden("bic-win-shell-0.1.0-dev1.dll");
        assert!(hits.iter().any(|h| h.contains("bic-win-shell-0.1.0")));
        assert!(hits.iter().any(|h| h.contains("dev1")));
    }

    #[test]
    fn staged_scan_ignores_third_party_versions() {
        // THIRD-PARTY-NOTICES.txt legitimately lists crates at 0.1.0.
        let notices = "byteorder-lite 0.1.0 - Unlicense OR MIT\n\
                       simd_helpers 0.1.0 - MIT\n\
                       unicode-vo 0.1.0 - MIT/Apache-2.0\n\
                       xmlwriter 0.1.0 - MIT\n";
        assert!(scan_text_for_forbidden(notices).is_empty());
        assert!(scan_text_for_forbidden("Version=\"1.0.0.0\"").is_empty());
    }

    #[test]
    fn staged_scan_is_case_insensitive() {
        let hits = scan_text_for_forbidden("TRUST-DEV-CERT.PS1");
        assert!(hits.iter().any(|h| h.contains("trust-dev-cert")));
        let hits = scan_text_for_forbidden("VERSION=\"0.1.0.0\"");
        assert!(hits.iter().any(|h| h.contains("version=\"0.1.0")));
        let hits = scan_text_for_forbidden("D6F197F4-302B-4BDA-9C9B-BD6300C919D3");
        assert!(hits.iter().any(|h| h.contains("d6f197f4")));
    }

    #[test]
    fn changelog_extract_returns_the_tagged_section() {
        let text = "## [1.0.0] - 2026-12-14\n\n- one\n\n## [0.9.0]\n\n- old\n";
        assert_eq!(
            changelog_extract(text, "v1.0.0").as_deref(),
            Some("- one\n")
        );
    }
}
