//! Pure fold from `bic_core::exec::Progress` into a renderable `ViewState`.
//!
//! Slint bindings read `ViewState`; they never interpret events directly.

use std::path::PathBuf;

use bic_core::exec::{Progress, StageName};
use bic_core::probe::{Kind, Probe};
use bic_core::report::{FileReport, JobReport, Warning};
use bic_core::Status;

use crate::argv::Launch;

#[derive(Debug, Clone)]
pub struct FileView {
    pub index: usize,
    pub total: usize,
    pub name: String,
    pub status: Option<Status>,
}

#[derive(Debug, Clone)]
pub struct ResultView {
    pub reached_all: bool,
    pub summary: String,
    pub auto_close: bool,
}

/// Pure view model for the selected-file card. `Probe` is mapped to this in
/// the I/O layer so formatting stays testable without touching the disk.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub name: String,
    pub bytes: u64,
    pub kind: Kind,
    pub pages: Option<u32>,
    pub width: u32,
    pub height: u32,
}

impl FileInfo {
    pub fn from_probe(name: String, bytes: u64, probe: &Probe) -> Self {
        Self {
            name,
            bytes,
            kind: probe.kind,
            pages: probe.pages,
            width: probe.width,
            height: probe.height,
        }
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Jpeg => "JPEG",
        Kind::Png => "PNG",
        Kind::WebP => "WebP",
        Kind::Pdf => "PDF",
        Kind::Unsupported => "unsupported format",
    }
}

/// One-file reads as `name, size, kind and detail`; batches show only the
/// count and total size so the line stays short.
pub fn format_file_info(infos: &[FileInfo]) -> String {
    if infos.is_empty() {
        return String::new();
    }
    if infos.len() == 1 {
        let info = &infos[0];
        let detail = match info.kind {
            Kind::Pdf => match info.pages {
                Some(pages) => format!("PDF, {pages} pages"),
                None => "PDF".to_owned(),
            },
            Kind::Jpeg | Kind::Png | Kind::WebP => {
                format!("{}, {}x{}", kind_label(info.kind), info.width, info.height)
            }
            Kind::Unsupported => "unsupported format".to_owned(),
        };
        format!("{}, {}, {}", info.name, format_bytes(info.bytes), detail)
    } else {
        let total: u64 = infos.iter().map(|info| info.bytes).sum();
        format!("{} files, {} total", infos.len(), format_bytes(total))
    }
}

#[derive(Debug, Clone, Default)]
pub struct ViewState {
    pub files: Vec<FileView>,
    /// Selected input shown in the header before the first engine event (Custom
    /// mode waits for Compress, so `files` is still empty then).
    pub selected_name: Option<String>,
    /// First produced output, used by §3.1 "Show in folder". The engine reports
    /// it as a string; it stays `None` for skipped/unreachable files.
    pub output_path: Option<PathBuf>,
    /// Reserved exclusively for §7.5 warning labels; never overwritten by
    /// the unreachable message (signed PDFs can be both).
    pub warning: Option<String>,
    pub unreachable_text: Option<String>,
    /// Measured minimum turned into a friendly target the user can retry with.
    /// Set only for an Unreachable file that reported `min_achievable_bytes`.
    pub suggested_target: Option<u64>,
    /// The user is present (Custom or a retry), so a finished job must leave
    /// the result row — including Show in folder — on screen.
    pub interactive: bool,
    /// Read-only selected-file description for the Custom panel.
    pub file_info: String,
    pub stage: Option<StageName>,
    pub try_harder: bool,
    pub custom_visible: bool,
    pub stopping: bool,
    pub result: Option<ResultView>,
    pub show_folder: bool,
    pub target_bytes: u64,
    pub allow_lower: bool,
}

/// Build the initial view from the invocation form. Bare-path launches and
/// requests that explicitly opt in (R5 `show_custom_ui`) open Custom mode;
/// other `--request` and `--preset` launches stay unattended.
pub fn initial_view(launch: &Launch) -> ViewState {
    ViewState {
        custom_visible: matches!(launch, Launch::Custom { .. })
            || matches!(launch, Launch::Request(r) if r.show_custom_ui),
        interactive: matches!(launch, Launch::Custom { .. })
            || matches!(launch, Launch::Request(r) if r.show_custom_ui),
        ..ViewState::default()
    }
}

/// §7.4 "Try harder…": restart with the target that was just reported as
/// unreachable and unlock lower quality so the engine can search below the
/// acceptable-quality floor.
pub fn try_harder_launch(state: &ViewState, paths: &[PathBuf]) -> Launch {
    Launch::Custom {
        paths: paths.to_vec(),
        target: Some(state.target_bytes),
        allow_lower: true,
    }
}

/// Handle a Cancel press. Only a live worker can be cancelled: latch
/// "Stopping…" then, and leave the view untouched otherwise so the caller can
/// dismiss the window instead of stranding a permanently-stuck UI.
pub fn request_cancel(state: &mut ViewState, job_active: bool) -> bool {
    if !job_active {
        return false;
    }
    state.stopping = true;
    state.try_harder = false;
    state.custom_visible = false;
    true
}

/// Fold one engine event into the renderable state. Pure: no I/O, no channel,
/// no Slint handles. Ordering matters — the caller must feed events in the
/// order `bic_core::exec` emits them.
pub fn apply(state: &mut ViewState, event: Progress) {
    match event {
        Progress::FileStarted { index, total, path } => {
            state.files.push(FileView {
                index,
                total,
                name: path.to_string_lossy().into_owned(),
                status: None,
            });
            // A new file supersedes the previous file's transient banner and
            // result. Later events for this file re-populate them.
            state.warning = None;
            state.stage = None;
            state.result = None;
            state.unreachable_text = None;
            state.suggested_target = None;
            state.try_harder = false;
            state.show_folder = false;
            state.output_path = None;
        }
        Progress::Warning { warnings, .. } => {
            // Spec §7.5: a label, shown before any encoding, not a modal. One
            // banner slot exists, so the first warning wins.
            if let Some(warning) = warnings.first() {
                state.warning = Some(warning_label(warning).to_owned());
            }
        }
        Progress::Stage { stage, .. } => {
            // Do not clear `warning`: it must stay visible through Encoding
            // and Finished for this file.
            state.stage = Some(stage);
        }
        Progress::FileFinished { index, report } => {
            state.target_bytes = report.target_bytes;
            // §3.1 reveals the produced file; the first output wins so a
            // multi-file batch never selects a later file instead.
            if state.output_path.is_none() {
                state.output_path = report.output.as_ref().map(PathBuf::from);
            }
            if let Some(file) = state.files.iter_mut().find(|file| file.index == index) {
                file.status = Some(report.status.clone());
            }
            if report.status == Status::Unreachable {
                // Spec §7.4: closest-achievable message, Try harder…, Cancel,
                // and never a success result or a folder button. The §7.5
                // `warning` label stays untouched — a signed PDF can be both
                // warned about and unreachable (controller ruling).
                state.try_harder = true;
                state.suggested_target = report.min_achievable_bytes.map(suggest_target);
                state.unreachable_text = Some(unreachable_summary(&report));
            }
        }
        Progress::Finished(job) => {
            // "Stopping…" was a request, not an outcome; the report is.
            state.stopping = false;
            apply_job_report(state, &job);
        }
    }
}

/// Exact §7.5 banner strings, as enumerated in the GUI design §5.
pub fn warning_label(warning: &Warning) -> &'static str {
    match warning {
        Warning::SignatureInvalidated => "signature invalidated",
        Warning::Encrypted => "encrypted",
        Warning::AnimatedRefused => "animated refused",
        Warning::UnsupportedFormat => "unsupported format",
    }
}

fn apply_job_report(state: &mut ViewState, job: &JobReport) {
    if let Some(first) = job.files.first() {
        state.target_bytes = first.target_bytes;
    }
    // Statuses come from the fold, not from the final report: a cancelled file
    // emits no FileFinished event, so its status stays `None` here and can
    // never be counted as a success.
    let reached_all = !state.files.is_empty()
        && state
            .files
            .iter()
            .all(|file| file.status == Some(Status::Ok));
    let ok = state
        .files
        .iter()
        .filter(|file| file.status == Some(Status::Ok))
        .count();
    let total = state
        .files
        .first()
        .map(|file| file.total)
        .unwrap_or(state.files.len());
    let summary = format!("Compressed {ok} of {total} files.");
    state.result = Some(ResultView {
        reached_all,
        summary,
        auto_close: reached_all && !state.interactive,
    });
    state.show_folder = reached_all;
}

/// Round a measured minimum up to a friendly, typeable target. A 10% margin
/// keeps the suggestion off the exact measured edge; the step grows with the
/// file size so the number stays easy to read (40 MB, not 38,774,797 bytes).
pub fn suggest_target(min: u64) -> u64 {
    let with_margin = min.saturating_add(min / 10);
    let step = if with_margin >= 100_000_000 {
        10_000_000
    } else if with_margin >= 10_000_000 {
        5_000_000
    } else if with_margin >= 1_000_000 {
        1_000_000
    } else if with_margin >= 100_000 {
        100_000
    } else {
        // parse_target's floor is 10,000 bytes.
        10_000
    };
    with_margin.div_ceil(step).saturating_mul(step)
}

fn unreachable_summary(report: &FileReport) -> String {
    let target = format_bytes(report.target_bytes);
    match report.min_achievable_bytes {
        Some(min) => format!(
            "Can't reach {target}. Closest is {}. Try {}.",
            format_bytes(min),
            format_bytes(suggest_target(min))
        ),
        None => format!(
            "Can't reach {target}. Even the lowest quality cannot fit it. \
             Try a smaller page range or fewer images."
        ),
    }
}

/// Binding §10-style human size (decimal KB/MB), matching the §7.4 example
/// "Can't reach 500 KB. Closest is 610 KB at acceptable quality."
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{} KB", (bytes as f64 / 1_000.0).round() as u64)
    } else {
        format!("{bytes} bytes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::argv::Launch;
    use bic_core::exec::{Progress, StageName};
    use bic_core::report::{FileReport, JobReport, Params, Warning};
    use bic_core::{Class, Status, SCHEMA};
    use bic_ipc::{Action, Origin, PolicyChoice, Request};
    use std::path::PathBuf;

    fn file_report(status: Status) -> FileReport {
        let reached = status == Status::Ok;
        FileReport {
            input: "doc.pdf".into(),
            output: None,
            status,
            in_bytes: 1_000,
            out_bytes: None,
            target_bytes: 500_000,
            reached,
            min_achievable_bytes: None,
            policy: Class::Document,
            params: Params::default(),
            warnings: Vec::new(),
        }
    }

    fn job_report(files: Vec<FileReport>) -> JobReport {
        JobReport {
            schema: SCHEMA,
            started_at: "2026-11-25T00:00:00Z".into(),
            duration_ms: 1,
            files,
        }
    }

    fn start(state: &mut ViewState) {
        apply(
            state,
            Progress::FileStarted {
                index: 0,
                total: 1,
                path: "doc.pdf".into(),
            },
        );
    }

    #[test]
    fn warning_is_visible_before_encoding() {
        let mut state = ViewState::default();
        start(&mut state);
        apply(
            &mut state,
            Progress::Warning {
                index: 0,
                warnings: vec![Warning::SignatureInvalidated],
            },
        );
        assert_eq!(state.warning.as_deref(), Some("signature invalidated"));
        // The warning is a label shown before any work starts, not a modal.
        assert_eq!(state.stage, None);

        apply(
            &mut state,
            Progress::Stage {
                index: 0,
                stage: StageName::Encoding,
            },
        );
        assert_eq!(state.warning.as_deref(), Some("signature invalidated"));
        assert_eq!(state.stage, Some(StageName::Encoding));
    }

    #[test]
    fn unreachable_opens_try_harder() {
        let mut state = ViewState::default();
        start(&mut state);
        // A signed PDF that cannot reach target is a core use case: the §7.5
        // warning and the §7.4 closest-achievable message must coexist.
        apply(
            &mut state,
            Progress::Warning {
                index: 0,
                warnings: vec![Warning::SignatureInvalidated],
            },
        );
        let mut report = file_report(Status::Unreachable);
        report.min_achievable_bytes = Some(610_000);
        apply(&mut state, Progress::FileFinished { index: 0, report });

        assert!(state.try_harder);
        assert!(state.result.is_none());
        assert!(!state.show_folder);
        assert_eq!(state.files[0].status, Some(Status::Unreachable));
        assert_eq!(state.warning.as_deref(), Some("signature invalidated"));
        let summary = state
            .unreachable_text
            .as_deref()
            .expect("no closest-achievable summary");
        assert!(summary.contains("Closest is"), "{summary}");
        assert!(summary.contains("610 KB"), "{summary}");
        assert_eq!(state.suggested_target, Some(700_000));
    }

    #[test]
    fn suggested_target_is_friendly_and_never_below_the_minimum() {
        // A 100 MB PDF reporting ~35.2 MB available gets a clean 40 MB target.
        assert_eq!(suggest_target(35_249_816), 40_000_000);
        assert_eq!(suggest_target(610_000), 700_000);
        assert_eq!(suggest_target(9_000), 10_000);
        assert!(suggest_target(u64::MAX) >= u64::MAX - 10_000_000);
        for min in [1, 9_999, 10_000, 99_999, 999_999, 9_999_999, 35_249_816] {
            assert!(suggest_target(min) >= min, "min {min}");
        }
    }

    #[test]
    fn a_new_file_clears_the_previous_suggestion() {
        let mut state = ViewState::default();
        start(&mut state);
        let mut report = file_report(Status::Unreachable);
        report.min_achievable_bytes = Some(35_249_816);
        apply(&mut state, Progress::FileFinished { index: 0, report });
        assert!(state.suggested_target.is_some());

        start(&mut state);
        assert_eq!(state.suggested_target, None);
    }

    #[test]
    fn skipped_file_is_not_reported_as_success() {
        let mut state = ViewState::default();
        start(&mut state);
        apply(
            &mut state,
            Progress::FileFinished {
                index: 0,
                report: file_report(Status::Skipped),
            },
        );
        apply(
            &mut state,
            Progress::Finished(job_report(vec![file_report(Status::Skipped)])),
        );

        assert_eq!(state.files[0].status, Some(Status::Skipped));
        let result = state.result.as_ref().expect("no result after Finished");
        assert!(!result.reached_all);
        assert!(!result.auto_close);
        assert!(!state.show_folder);
    }

    #[test]
    fn full_success_auto_closes() {
        let mut state = ViewState::default();
        start(&mut state);
        apply(
            &mut state,
            Progress::FileStarted {
                index: 1,
                total: 2,
                path: "other.pdf".into(),
            },
        );
        let mut first = file_report(Status::Ok);
        first.output = Some("doc-compressed.pdf".into());
        apply(
            &mut state,
            Progress::FileFinished {
                index: 0,
                report: first,
            },
        );
        let mut second = file_report(Status::Ok);
        second.output = Some("other-compressed.pdf".into());
        apply(
            &mut state,
            Progress::FileFinished {
                index: 1,
                report: second,
            },
        );
        apply(
            &mut state,
            Progress::Finished(job_report(vec![
                file_report(Status::Ok),
                file_report(Status::Ok),
            ])),
        );

        let result = state.result.as_ref().expect("no result after Finished");
        assert!(result.reached_all);
        assert!(result.auto_close);
        assert!(state.show_folder);
        // §3.1 reveals the produced output; a later file cannot replace it.
        assert_eq!(state.output_path, Some(PathBuf::from("doc-compressed.pdf")));
    }

    #[test]
    fn interactive_success_keeps_the_result_row_open() {
        let mut state = ViewState {
            interactive: true,
            ..ViewState::default()
        };
        start(&mut state);
        apply(
            &mut state,
            Progress::FileFinished {
                index: 0,
                report: file_report(Status::Ok),
            },
        );
        apply(
            &mut state,
            Progress::Finished(job_report(vec![file_report(Status::Ok)])),
        );
        let result = state.result.as_ref().expect("no result after Finished");
        assert!(result.reached_all);
        assert!(!result.auto_close, "Show in folder must stay clickable");
        assert!(state.show_folder);
    }

    #[test]
    fn file_info_formats_single_file_and_batch() {
        let one = FileInfo {
            name: "proceedings.pdf".into(),
            bytes: 104_971_311,
            kind: Kind::Pdf,
            pages: Some(624),
            width: 0,
            height: 0,
        };
        assert_eq!(
            format_file_info(std::slice::from_ref(&one)),
            "proceedings.pdf, 105.0 MB, PDF, 624 pages"
        );
        let image = FileInfo {
            name: "photo.jpg".into(),
            bytes: 40_000,
            kind: Kind::Jpeg,
            pages: None,
            width: 4000,
            height: 3000,
        };
        assert_eq!(
            format_file_info(std::slice::from_ref(&image)),
            "photo.jpg, 40 KB, JPEG, 4000x3000"
        );
        assert_eq!(format_file_info(&[one, image]), "2 files, 105.0 MB total");
        assert_eq!(format_file_info(&[]), "");
    }

    #[test]
    fn try_harder_prefills_target_and_unlocks_lower_quality() {
        let mut state = ViewState::default();
        start(&mut state);
        let mut report = file_report(Status::Unreachable);
        report.target_bytes = 500_000;
        report.min_achievable_bytes = Some(610_000);
        apply(&mut state, Progress::FileFinished { index: 0, report });

        assert!(state.try_harder);
        let paths = vec![PathBuf::from("doc.pdf")];
        match try_harder_launch(&state, &paths) {
            Launch::Custom {
                paths: got,
                target,
                allow_lower,
            } => {
                assert_eq!(got, paths);
                assert_eq!(target, Some(500_000));
                assert!(allow_lower);
            }
            other => panic!("expected a Custom launch, got {other:?}"),
        }
    }

    #[test]
    fn cancel_without_a_job_does_not_latch_stopping() {
        let mut state = ViewState {
            custom_visible: true,
            ..ViewState::default()
        };
        // Custom panel Cancel before Compress: no worker, so no "Stopping…".
        assert!(!request_cancel(&mut state, false));
        assert!(!state.stopping);
        assert!(state.custom_visible);

        // A live worker does latch it until Progress::Finished clears it.
        assert!(request_cancel(&mut state, true));
        assert!(state.stopping);
        assert!(!state.custom_visible);
        apply(
            &mut state,
            Progress::Finished(job_report(vec![file_report(Status::Skipped)])),
        );
        assert!(!state.stopping);
    }

    #[test]
    fn custom_visibility_is_driven_by_launch_kind() {
        let bare = Launch::Custom {
            paths: vec![PathBuf::from("doc.pdf")],
            target: None,
            allow_lower: false,
        };
        let preset = Launch::Preset {
            target: 500_000,
            paths: vec![PathBuf::from("doc.pdf")],
        };
        assert!(initial_view(&bare).custom_visible);
        assert!(!initial_view(&preset).custom_visible);
    }

    /// R5: the Custom verb's request must opt in to the full GUI; without the
    /// flag a `--request` launch stays unattended (compact progress window).
    #[test]
    fn custom_request_opens_full_gui() {
        let launch = Launch::Request(Request {
            schema: SCHEMA,
            action: Action::Custom,
            target_bytes: 1_048_576,
            policy: PolicyChoice::Auto,
            paths: vec![PathBuf::from("doc.pdf")],
            origin: Origin::WinShell,
            show_custom_ui: true,
        });
        assert!(initial_view(&launch).custom_visible);
    }

    #[test]
    fn plain_request_stays_compact() {
        let launch = Launch::Request(Request {
            schema: SCHEMA,
            action: Action::Preset,
            target_bytes: 512_000,
            policy: PolicyChoice::Auto,
            paths: vec![PathBuf::from("doc.pdf")],
            origin: Origin::WinShell,
            show_custom_ui: false,
        });
        assert!(!initial_view(&launch).custom_visible);
    }

    #[test]
    fn empty_args_launch_opens_interactive_custom_window() {
        let launch = Launch::Custom {
            paths: Vec::new(),
            target: None,
            allow_lower: false,
        };
        let view = initial_view(&launch);
        assert!(view.custom_visible);
        assert!(view.interactive);
        assert!(view.files.is_empty());
        assert!(view.selected_name.is_none());
    }
}
