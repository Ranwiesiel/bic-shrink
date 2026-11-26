//! Worker-thread bridge between the GUI and `bic_core::exec`.
//!
//! `start` is called from the first-frame callback only. The worker never
//! touches Slint state: it forwards every `Progress` in emission order to the
//! bounded channel that the UI timer drains.

use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;

use bic_core::exec::{run, run_merge, CancelToken, JobOptions, Progress, StageName};
use bic_core::report::JobReport;
use bic_core::Status;
use bic_ipc::{parse_target, Action};

use crate::argv::Launch;
use crate::config::Config;
use crate::trace::{format_line, Clock, SystemClock};

pub(crate) const DEFAULT_TARGET: u64 = 1_048_576;

/// Ownership of the engine thread. `cancel` is the cooperative stop handle;
/// `join` is kept so a completed job can be reaped after the event loop exits.
pub struct JobHandle {
    pub cancel: CancelToken,
    join: Option<JoinHandle<()>>,
}

impl JobHandle {
    /// Wait for the worker. Only call after `Progress::Finished` has been
    /// drained: a still-sending worker can block forever on the bounded
    /// channel once the UI pump has stopped.
    pub fn join(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Map a launch form to engine options. A Custom launch carries the user's
/// chosen target and allow-lower flag (the Try harder restart pre-fills both);
/// `target: None` falls back to the saved config target.
pub fn job_options(launch: &Launch, config: &Config) -> anyhow::Result<(Vec<PathBuf>, JobOptions)> {
    let (paths, target, policy, allow_lower) = match launch {
        Launch::Request(request) => (
            request.paths.clone(),
            request.target_bytes,
            request.policy.clone(),
            false,
        ),
        Launch::Preset { target, paths } => (paths.clone(), *target, config.policy.clone(), false),
        Launch::Custom {
            paths,
            target,
            allow_lower,
        } => (
            paths.clone(),
            target.unwrap_or_else(|| {
                parse_target(&config.last_custom_target).unwrap_or(DEFAULT_TARGET)
            }),
            config.policy.clone(),
            *allow_lower,
        ),
    };
    Ok((
        paths,
        JobOptions {
            target,
            policy,
            allow_lower,
            out_dir: None,
        },
    ))
}

/// Spawn one worker for the launch. Every engine event is forwarded to `tx`
/// unchanged, so the UI fold observes the original `Progress` order.
pub fn start(
    launch: Launch,
    config: &Config,
    tx: SyncSender<Progress>,
) -> anyhow::Result<JobHandle> {
    let merge = matches!(&launch, Launch::Request(request) if request.action == Action::MergePdf);
    let (paths, opts) = job_options(&launch, config)?;
    let cancel = CancelToken::new();
    let worker_cancel = cancel.clone();
    let trace_enabled = std::env::var_os("BIC_TRACE").is_some();

    let join = std::thread::spawn(move || {
        if trace_enabled {
            eprintln!("{}", format_line("job_start", SystemClock.micros()));
        }
        let mut on = |event: Progress| {
            if trace_enabled {
                if let Progress::Stage { stage, .. } = &event {
                    eprintln!(
                        "{}",
                        format_line(stage_trace_name(*stage), SystemClock.micros())
                    );
                }
            }
            // A closed receiver only means the window is gone; never let a
            // send failure unwind through the engine.
            let _ = tx.send(event);
        };
        if merge {
            run_merge(&paths, &opts, &worker_cancel, &mut on);
        } else {
            run(&paths, &opts, &worker_cancel, &mut on);
        }
    });
    Ok(JobHandle {
        cancel,
        join: Some(join),
    })
}

/// Shared exit-code contract. Mirrors the CLI's produced/hard-failure split;
/// the brief pins empty reports to 3 (the CLI's 4 there is headless-only).
pub fn exit_code(report: &JobReport) -> i32 {
    if report.files.is_empty() {
        return 3;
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
    } else if report.files.iter().all(|f| f.status == Status::Ok) {
        0
    } else {
        1
    }
}

/// Names for the optional `BIC_TRACE` lines emitted by the worker, so the
/// startup trace can be checked against job stages without a second clock.
fn stage_trace_name(stage: StageName) -> &'static str {
    match stage {
        StageName::Analysing => "stage_analysing",
        StageName::Searching => "stage_searching",
        StageName::Encoding => "stage_encoding",
        StageName::Verifying => "stage_verifying",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::argv::Launch;
    use crate::config::Config;
    use bic_core::report::{FileReport, JobReport, Params};
    use bic_core::{Class, Status};
    use bic_ipc::{Action, Origin, PolicyChoice, Request, SCHEMA};
    use std::path::PathBuf;

    fn file(status: Status) -> FileReport {
        FileReport {
            input: "a.pdf".into(),
            output: None,
            status,
            in_bytes: 1_000,
            out_bytes: None,
            target_bytes: 500_000,
            reached: false,
            min_achievable_bytes: None,
            policy: Class::Document,
            params: Params::default(),
            warnings: Vec::new(),
        }
    }

    fn job(files: Vec<FileReport>) -> JobReport {
        JobReport {
            schema: SCHEMA,
            started_at: "2026-11-25T00:00:00Z".into(),
            duration_ms: 1,
            files,
        }
    }

    #[test]
    fn exit_codes_follow_the_shared_contract() {
        // all Ok -> 0; one Ok + one Failed -> 1; all Failed -> 3; all Unreachable -> 4;
        // empty files -> 3. Build JobReport values directly.
        assert_eq!(exit_code(&job(vec![file(Status::Ok), file(Status::Ok)])), 0);
        assert_eq!(
            exit_code(&job(vec![file(Status::Ok), file(Status::Failed)])),
            1
        );
        assert_eq!(
            exit_code(&job(vec![file(Status::Failed), file(Status::Failed)])),
            3
        );
        assert_eq!(
            exit_code(&job(vec![
                file(Status::Unreachable),
                file(Status::Unreachable)
            ])),
            4
        );
        assert_eq!(
            exit_code(&job(vec![file(Status::Unreachable), file(Status::Ok)])),
            1
        );
        assert_eq!(exit_code(&job(Vec::new())), 3);
    }

    #[test]
    fn request_launch_maps_to_job_options() {
        // Launch::Request with action Preset, target_bytes 512000, policy Auto ->
        // opts.target == 512000, allow_lower == false, paths preserved as PathBuf.
        let request = Request {
            schema: SCHEMA,
            action: Action::Preset,
            target_bytes: 512_000,
            policy: PolicyChoice::Auto,
            paths: vec![PathBuf::from("a.pdf"), PathBuf::from("b.pdf")],
            origin: Origin::Direct,
            show_custom_ui: false,
        };
        let launch = Launch::Request(request);
        let config = Config::default();
        let (paths, opts) = job_options(&launch, &config).unwrap();
        assert_eq!(paths, vec![PathBuf::from("a.pdf"), PathBuf::from("b.pdf")]);
        assert_eq!(opts.target, 512_000);
        assert_eq!(opts.policy, PolicyChoice::Auto);
        assert!(!opts.allow_lower);
    }

    #[test]
    fn custom_launch_uses_config_target_and_policy() {
        let config = Config {
            policy: PolicyChoice::Photo,
            last_custom_target: "1 MB".into(),
            show_in_folder_after: true,
        };
        let launch = Launch::Custom {
            paths: vec![PathBuf::from("a.pdf")],
            target: None,
            allow_lower: false,
        };
        let (paths, opts) = job_options(&launch, &config).unwrap();
        assert_eq!(paths, vec![PathBuf::from("a.pdf")]);
        assert_eq!(opts.target, 1_048_576);
        assert_eq!(opts.policy, PolicyChoice::Photo);
        assert!(!opts.allow_lower);

        // A Try harder restart carries an explicit target and unlocks lower
        // quality; the saved config target must not override either.
        let restart = Launch::Custom {
            paths: vec![PathBuf::from("a.pdf")],
            target: Some(610_000),
            allow_lower: true,
        };
        let (_, opts) = job_options(&restart, &config).unwrap();
        assert_eq!(opts.target, 610_000);
        assert!(opts.allow_lower);
    }
}
