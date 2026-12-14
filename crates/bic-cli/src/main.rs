//! Headless `bic` CLI: target parsing, exit codes and the JSON report surface.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Result};
use bic_core::exec::{run, run_merge, CancelToken, JobOptions};
use bic_core::probe::Kind;
use bic_core::{PolicyChoice, Status};
use bic_ipc::{parse_target, JobReport, SCHEMA};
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
    // The instance lock is held for the whole job: `_guard` is a named
    // binding, so it is dropped only when `compress` returns.
    let _guard = match bic_ipc::instance::InstanceGuard::acquire() {
        Ok(guard) => guard,
        Err(bic_ipc::instance::AcquireError::Busy) => {
            eprintln!("bic: another bic job is running");
            return Ok(3);
        }
        Err(bic_ipc::instance::AcquireError::Io(err)) => return Err(anyhow!(err)),
    };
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
    // Same contract as `compress`: the guard is held for the whole job.
    let _guard = match bic_ipc::instance::InstanceGuard::acquire() {
        Ok(guard) => guard,
        Err(bic_ipc::instance::AcquireError::Busy) => {
            eprintln!("bic: another bic job is running");
            return Ok(3);
        }
        Err(bic_ipc::instance::AcquireError::Io(err)) => return Err(anyhow!(err)),
    };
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
