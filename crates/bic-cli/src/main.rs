//! Headless `bic` CLI: target parsing, exit codes and the JSON report surface.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Result};
use bic_core::exec::{run, run_merge, CancelToken, JobOptions};
use bic_core::probe::Kind;
use bic_core::{PolicyChoice, Status};
use bic_ipc::{JobReport, SCHEMA};
use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(name = "bic", about = "Built-in image compressor", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Compress(CompressArgs),
    Merge(MergeArgs),
    Probe(ProbeArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PolicyArg {
    Auto,
    Document,
    Photo,
}

impl From<PolicyArg> for PolicyChoice {
    fn from(value: PolicyArg) -> Self {
        match value {
            PolicyArg::Auto => Self::Auto,
            PolicyArg::Document => Self::Document,
            PolicyArg::Photo => Self::Photo,
        }
    }
}

#[derive(Debug, Args)]
struct CompressArgs {
    /// Target size: `500k`, `500 KB`, `1,5 MB`, `2mb` or a bare byte count.
    #[arg(long, value_parser = parse_target)]
    target: u64,

    /// Compression policy.
    #[arg(long, value_enum, default_value_t = PolicyArg::Auto)]
    policy: PolicyArg,

    /// Permit a lower quality tier when the target cannot otherwise be reached.
    #[arg(long, action = ArgAction::SetTrue)]
    allow_lower_quality: bool,

    /// Write compressed files to DIR instead of beside each input.
    #[arg(long, value_name = "DIR")]
    out_dir: Option<PathBuf>,

    /// Emit a JobReport on stdout and suppress all human output.
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,

    /// Input files (after `--`).
    #[arg(last = true, required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
}

/// Merge images into one target-size PDF (one page per image).
#[derive(Debug, Args)]
struct MergeArgs {
    /// Combined target size for the resulting PDF.
    #[arg(long, value_parser = parse_target)]
    target: u64,

    /// Emit a JobReport on stdout and suppress all human output.
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,

    /// Input images (after `--`).
    #[arg(last = true, required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
}

/// Cheap pre-flight check: report format metadata without touching pixels.
#[derive(Debug, Args)]
struct ProbeArgs {
    /// Emit a schema-1 probe object on stdout instead of a human summary.
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,

    /// Exactly one input file (after `--`).
    #[arg(last = true, required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
}

#[derive(Serialize)]
struct ProbeReport<'a> {
    schema: u32,
    input: &'a str,
    kind: &'static str,
    width: u32,
    height: u32,
    pages: Option<u32>,
    encrypted: bool,
    signed: bool,
    animated: bool,
}

fn kind_str(kind: Kind) -> &'static str {
    match kind {
        Kind::Jpeg => "jpeg",
        Kind::Png => "png",
        Kind::WebP => "webp",
        Kind::Pdf => "pdf",
        Kind::Unsupported => "unsupported",
    }
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.command {
        Command::Compress(args) => match compress(args) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("bic: {err:#}");
                2
            }
        },
        Command::Merge(args) => match merge(args) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("bic: {err:#}");
                2
            }
        },
        Command::Probe(args) => match probe(args) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("bic: {err:#}");
                2
            }
        },
    };
    std::process::exit(code);
}

fn compress(args: CompressArgs) -> Result<i32> {
    let opts = JobOptions {
        target: args.target,
        policy: args.policy.into(),
        allow_lower: args.allow_lower_quality,
        out_dir: args.out_dir,
    };
    let report = run(&args.paths, &opts, &CancelToken::new(), &mut |_| {});
    let code = exit_code(&report);
    if args.json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        print_human(&report);
    }
    Ok(code)
}

fn merge(args: MergeArgs) -> Result<i32> {
    let opts = JobOptions {
        target: args.target,
        policy: PolicyChoice::Auto,
        allow_lower: false,
        out_dir: None,
    };
    let report = run_merge(&args.paths, &opts, &CancelToken::new(), &mut |_| {});
    let code = exit_code(&report);
    if args.json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        print_human(&report);
    }
    Ok(code)
}

fn probe(args: ProbeArgs) -> Result<i32> {
    if args.paths.len() != 1 {
        bail!("probe expects exactly one path (got {})", args.paths.len());
    }
    let path = &args.paths[0];
    let found = bic_core::probe::probe(path)
        .map_err(|err| anyhow!("cannot probe {}: {err:#}", path.display()))?;
    let input = path.to_string_lossy();
    let report = ProbeReport {
        schema: SCHEMA,
        input: &input,
        kind: kind_str(found.kind),
        width: found.width,
        height: found.height,
        pages: found.pages,
        encrypted: found.encrypted,
        signed: found.signed,
        animated: found.animated,
    };
    if args.json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!(
            "{input}: {} {}x{} pages={:?} encrypted={} signed={} animated={}",
            report.kind,
            report.width,
            report.height,
            report.pages,
            report.encrypted,
            report.signed,
            report.animated
        );
    }
    Ok(0)
}

/// Shared exit-code contract: 0 all reached, 1 partial, 2 usage (in `main`),
/// 3 nothing produced with a hard failure, 4 nothing produced, all unreachable.
fn exit_code(report: &JobReport) -> i32 {
    if !report.files.is_empty() && report.files.iter().all(|f| f.reached) {
        return 0;
    }
    let produced = report.files.iter().any(|f| f.status == Status::Ok);
    let hard_failure = report
        .files
        .iter()
        .any(|f| matches!(f.status, Status::Failed | Status::Skipped));
    if !produced && hard_failure {
        3
    } else if !produced {
        4
    } else {
        1
    }
}

fn print_human(report: &JobReport) {
    for f in &report.files {
        let state = match f.status {
            Status::Ok => "ok".to_string(),
            Status::Failed => "failed".to_string(),
            Status::Unreachable => format!(
                "unreachable (closest {} bytes)",
                f.min_achievable_bytes.unwrap_or(0)
            ),
            Status::Skipped => "skipped".to_string(),
        };
        match &f.output {
            Some(out) => println!(
                "{}: {} -> {} ({} bytes)",
                f.input,
                state,
                out,
                f.out_bytes.unwrap_or(0)
            ),
            None => println!("{}: {}", f.input, state),
        }
    }
    let reached = report.files.iter().filter(|f| f.reached).count();
    println!(
        "{} file(s): {} reached, {} not reached",
        report.files.len(),
        reached,
        report.files.len() - reached
    );
}

/// `k`/`kb` and `m`/`mb` are binary multiples (1024 and 1_048_576); a bare
/// number is a byte count. Spacing is insignificant and `,` == `.`.
pub fn parse_target(s: &str) -> Result<u64> {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    let (number, multiplier) = if let Some(rest) = lower.strip_suffix("kb") {
        (&compact[..rest.len()], 1024)
    } else if let Some(rest) = lower.strip_suffix("mb") {
        (&compact[..rest.len()], 1024 * 1024)
    } else if let Some(rest) = lower.strip_suffix('k') {
        (&compact[..rest.len()], 1024)
    } else if let Some(rest) = lower.strip_suffix('m') {
        (&compact[..rest.len()], 1024 * 1024)
    } else {
        (compact.as_str(), 1)
    };

    let decimal = number.replace(',', ".");
    let bytes =
        decimal_value(&decimal, multiplier).ok_or_else(|| anyhow!("invalid target: {s:?}"))?;
    if bytes < 10_000 {
        bail!("target must be at least 10 KB (got {bytes} bytes)");
    }
    Ok(bytes)
}

/// Exact decimal conversion with round-to-nearest; avoids float drift on
/// fractional sizes such as `1,5 MB`.
fn decimal_value(decimal: &str, multiplier: u64) -> Option<u64> {
    if decimal.is_empty() {
        return None;
    }
    let (whole, frac) = match decimal.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (decimal, None),
    };
    if !whole.is_empty() && !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let base = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().ok()?
    };
    let mut value = base.checked_mul(multiplier)?;
    if let Some(frac) = frac {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        // Beyond 18 digits the discarded contribution is far below one byte.
        let keep = frac.len().min(18);
        let digits = frac[..keep].parse::<u128>().ok()?;
        let scale = 10u128.pow(keep as u32);
        let extra = (digits * multiplier as u128 + scale / 2) / scale;
        value = value.checked_add(extra as u64)?;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_size_forms_people_actually_type() {
        assert_eq!(parse_target("500k").unwrap(), 512_000);
        assert_eq!(parse_target("500 KB").unwrap(), 512_000);
        assert_eq!(parse_target("1 MB").unwrap(), 1_048_576);
        assert_eq!(parse_target("1,5 MB").unwrap(), 1_572_864);
        assert_eq!(parse_target("2mb").unwrap(), 2_097_152);
        assert_eq!(parse_target("102400").unwrap(), 102_400);
        assert!(parse_target("9 KB").is_err()); // below the 10 KB floor
        assert!(parse_target("banana").is_err());
    }
}
