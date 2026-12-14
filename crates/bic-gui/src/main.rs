#![windows_subsystem = "windows"]

mod argv;
mod config;
mod drop;
mod job;
mod state;
mod trace;

slint::include_modules!();

use bic_core::exec::{Progress, StageName};
use bic_core::probe::Kind;
use bic_core::report::JobReport;
use bic_ipc::instance::{default_lock_path, InstanceGuard};
use bic_ipc::{parse_target, PolicyChoice};
use slint::{ComponentHandle, Timer, TimerMode};
use state::ViewState;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};
use trace::{SystemClock, Trace, CHECKPOINTS};

use crate::argv::Launch;
use crate::config::Config;

/// State owned by the UI thread. The pump folds channels into `view` and
/// stores the terminal report for the process exit code; `sync_window` reads
/// only `view`, so draining the drop channel can start a job without touching
/// either side.
#[derive(Default)]
struct UiState {
    view: ViewState,
    final_report: Option<JobReport>,
    /// A worker is running and has not emitted `Progress::Finished` yet.
    job_active: bool,
}

/// Copy a `ViewState` into the Slint properties. The event fold stays pure;
/// the timer calls this with accumulated state after draining each `Progress`
/// batch. Crate-visible so the pump can reuse it directly.
pub(crate) fn sync_window(app: &AppWindow, state: &ViewState) {
    app.set_file_info_text(state.file_info.as_str().into());
    app.set_file_name(
        state
            .files
            .first()
            .map(|file| file.name.as_str())
            .or(state.selected_name.as_deref())
            .unwrap_or("")
            .into(),
    );
    // Cooperative cancellation has no stage of its own; it overrides the
    // label until Progress::Finished supplies the real outcome.
    let stage_text = if state.stopping {
        "Stopping…"
    } else if state.suggested_target.is_some() || state.try_harder {
        "Target not reached"
    } else if let Some(result) = &state.result {
        if result.reached_all {
            "Done"
        } else {
            "Finished"
        }
    } else {
        match state.stage {
            Some(stage) => stage_label(stage),
            None => "Starting…",
        }
    };
    app.set_stage_text(stage_text.into());
    app.set_warning_text(state.warning.as_deref().unwrap_or("").into());
    app.set_try_harder_visible(state.try_harder);
    app.set_custom_visible(state.custom_visible);
    app.set_stopping(state.stopping);
    // An unreachable message and a §7.5 warning can be visible at once: the
    // warning owns `warning-text`, so the closest-achievable text goes here.
    let result_text = state
        .unreachable_text
        .as_deref()
        .or_else(|| state.result.as_ref().map(|result| result.summary.as_str()))
        .unwrap_or("");
    app.set_result_text(result_text.into());
    app.set_show_folder_visible(state.show_folder);
    let progress = progress_value(state);
    app.set_progress(progress as f32);
    app.set_progress_text(
        if state.files.is_empty() {
            String::new()
        } else {
            format!("{:.0}%", progress * 100.0)
        }
        .into(),
    );
    let total = state
        .files
        .first()
        .map(|file| file.total)
        .unwrap_or(state.files.len());
    let current = state
        .files
        .iter()
        .rev()
        .find(|file| file.status.is_none())
        .or_else(|| state.files.last());
    app.set_file_count_text(
        if state.files.is_empty() {
            String::new()
        } else {
            format!(
                "File {} of {}",
                current.map(|file| file.index + 1).unwrap_or(total),
                total
            )
        }
        .into(),
    );
    let suggestion = state
        .suggested_target
        .map(|target| format!("Use {}", state::format_bytes(target)));
    app.set_suggestion_text(suggestion.as_deref().unwrap_or("").into());
    app.set_suggestion_visible(suggestion.is_some());
    // `target-text`, `policy-text` and `allow-lower` are Custom inputs owned by
    // the user between Compress clicks. The 16 ms pump must not reset them;
    // they are written only by `bind_custom_inputs` and Try harder… below.
}

/// Read-only description of the selection. Probing a large PDF is slow, so
/// this runs on a worker thread and only the finished string reaches the UI.
fn collect_file_info(paths: &[PathBuf]) -> String {
    let mut infos = Vec::with_capacity(paths.len());
    for path in paths {
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        match bic_core::probe::probe(path) {
            Ok(probe) => infos.push(state::FileInfo::from_probe(name, bytes, &probe)),
            Err(_) => infos.push(state::FileInfo {
                name,
                bytes,
                kind: Kind::Unsupported,
                pages: None,
                width: 0,
                height: 0,
            }),
        }
    }
    state::format_file_info(&infos)
}

fn spawn_info_probe(paths: Vec<PathBuf>, tx: mpsc::Sender<String>) {
    std::thread::spawn(move || {
        let text = collect_file_info(&paths);
        let _ = tx.send(text);
    });
}

/// Write the Custom inputs once when the panel opens (or reopens via Try
/// harder…), never on every pump tick.
/// Display a byte count with a decimal unit, matching the recommendation text.
/// `parse_target` keeps the frozen contract; Compress composes a bare byte
/// count from this value and the selected unit before calling it.
fn target_display(bytes: u64) -> (String, &'static str) {
    if bytes >= 1_000_000 {
        (format!("{:.3}", bytes as f64 / 1_000_000.0), "MB")
    } else if bytes >= 1_000 {
        (format!("{:.1}", bytes as f64 / 1_000.0), "KB")
    } else {
        (bytes.to_string(), "B")
    }
}

fn unit_multiplier(unit: &str) -> u64 {
    match unit {
        "KB" => 1_000,
        "MB" => 1_000_000,
        _ => 1,
    }
}

/// Parse a plain number in the selected unit into bytes. Returns `None` when
/// the field already carries its own suffix, so the caller can fall back to
/// the frozen `parse_target` form.
fn numeric_bytes(text: &str, multiplier: u64) -> Option<u64> {
    let plain = text.trim().replace(',', ".");
    if plain.is_empty() {
        return None;
    }
    let (whole, frac) = plain.split_once('.').unwrap_or((&plain, ""));
    if !whole.is_empty() && !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac.is_empty() && !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let base = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().ok()?
    };
    let mut value = base.checked_mul(multiplier)?;
    if !frac.is_empty() {
        let keep = frac.len().min(18);
        let digits = frac[..keep].parse::<u128>().ok()?;
        let scale = 10u128.pow(keep as u32);
        let extra = (digits * multiplier as u128 + scale / 2) / scale;
        value = value.checked_add(extra as u64)?;
    }
    Some(value)
}

fn bind_custom_inputs(app: &AppWindow, state: &ViewState, config: &Config) {
    let (value, unit) = target_display(state.target_bytes);
    app.set_target_text(value.into());
    app.set_unit_text(unit.into());
    app.set_policy_text(policy_label(&config.policy).into());
    app.set_allow_lower(state.allow_lower);
}

/// Drain one channel in emission order into the shared UI state. The timer
/// and the shutdown path both use this. Dropped paths are a different kind of
/// input (a new job, not a state event), so they are drained in the timer
/// closure rather than through this fold.
fn drain_progress(rx: &mut mpsc::Receiver<Progress>, ui: &mut UiState) {
    // `try_recv` preserves emission order. Fold the whole batch before the
    // caller binds it to Slint: that is what keeps a §7.5 Warning visible
    // before and through Encoding and never shows an intermediate stage alone.
    while let Ok(event) = rx.try_recv() {
        if let Progress::Finished(report) = &event {
            ui.final_report = Some(report.clone());
            ui.job_active = false;
        }
        state::apply(&mut ui.view, event);
    }
}

/// How long a launch parked on the instance lock keeps waiting before the
/// GUI gives up and drops it.
const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(120);

/// State of the instance-lock wait.
#[derive(Default)]
struct LockWait {
    /// When the first launch was parked; `None` once no launch is parked.
    since: Option<Instant>,
    /// Set once the 120 s give-up dropped the parked launch.
    abandoned: bool,
}

impl LockWait {
    /// End the wait: nothing is parked and there is no give-up.
    fn end(&mut self) {
        self.since = None;
        self.abandoned = false;
    }
}

/// Lock-related shared state: the held instance guard, the launch parked
/// while another process holds the lock, and the wait anchor.
struct LockState {
    instance: Rc<RefCell<Option<InstanceGuard>>>,
    pending: Rc<RefCell<Option<Launch>>>,
    wait: Rc<RefCell<LockWait>>,
}

/// Start (or restart) one job. Reset the per-job view and the terminal report
/// so a Try harder restart cannot inherit the previous attempt's exit code.
///
/// The job takes the cross-process instance lock first: when the lock is
/// free the guard is stored in `lock.instance` (held for the UI lifetime)
/// and the job starts; when another process holds it, the launch is parked
/// in `lock.pending` and the UI waits for the pump to retry.
fn start_job(
    launch: Launch,
    config: &Config,
    tx: &SyncSender<Progress>,
    job_slot: &Rc<RefCell<Option<job::JobHandle>>>,
    ui: &Rc<RefCell<UiState>>,
    app: &AppWindow,
    lock: &LockState,
) {
    // The GUI holds the lock for its lifetime once it has one: a later
    // job in the same process must not see its own guard as contention.
    if lock.instance.borrow().is_none() {
        match InstanceGuard::try_acquire_at(default_lock_path()) {
            Ok(Some(guard)) => {
                *lock.instance.borrow_mut() = Some(guard);
                // The parked launch is superseded by this one: a leftover
                // `pending` would keep the "waiting" text and the disabled
                // Compress button stuck forever.
                *lock.pending.borrow_mut() = None;
            }
            Ok(None) => {
                // Another process holds the lock: park the launch (the
                // first request wins) and wait for the pump to retry.
                if lock.pending.borrow().is_none() {
                    *lock.pending.borrow_mut() = Some(launch);
                }
                // A new park supersedes any earlier (abandoned) wait state.
                *lock.wait.borrow_mut() = LockWait {
                    since: Some(Instant::now()),
                    abandoned: false,
                };
                app.set_stage_text("Another compression is running. Waiting…".into());
                return;
            }
            Err(err) => {
                eprintln!("bic-gui: cannot open the instance lock: {err}");
                return;
            }
        }
    }
    // A job is starting, so no launch is parked and any earlier give-up state
    // is over: end the wait whether the lock was just taken or already held.
    lock.wait.borrow_mut().end();
    {
        let mut ui = ui.borrow_mut();
        ui.final_report = None;
        ui.job_active = false;
        let view = &mut ui.view;
        view.files.clear();
        view.warning = None;
        view.unreachable_text = None;
        view.suggested_target = None;
        view.stage = None;
        view.try_harder = false;
        view.stopping = false;
        view.result = None;
        view.show_folder = false;
        view.output_path = None;
        view.custom_visible = false;
    }
    match job::start(launch, config, tx.clone()) {
        Ok(handle) => {
            *job_slot.borrow_mut() = Some(handle);
            ui.borrow_mut().job_active = true;
        }
        Err(err) => eprintln!("bic-gui: cannot start job: {err:#}"),
    }
}

/// Only bare-path Custom launches and requests that explicitly opt into the
/// Custom UI wait for the Compress click. Every other launch form starts its
/// job after the first frame.
fn is_unattended(launch: &Launch) -> bool {
    !matches!(launch, Launch::Custom { .. })
        && !matches!(launch, Launch::Request(request) if request.show_custom_ui)
}

/// Target shown in the Custom panel. A shell request already carries the
/// chosen preset size (or the Custom prefill), so it must not be replaced by
/// the saved config value.
fn target_for_view(launch: &Launch, config: &Config) -> u64 {
    match launch {
        Launch::Custom { target, .. } => target.unwrap_or_else(|| {
            parse_target(&config.last_custom_target).unwrap_or(job::DEFAULT_TARGET)
        }),
        Launch::Request(request) => request.target_bytes,
        Launch::Preset { target, .. } => *target,
    }
}

/// Deterministic 0..1 fill from completed files plus the current file's stage.
/// No animation: the bar only advances when the engine reports real progress.
fn progress_value(state: &ViewState) -> f64 {
    if state.files.is_empty() {
        return 0.0;
    }
    if state.result.is_some() || state.try_harder || state.suggested_target.is_some() {
        return 1.0;
    }
    let total = state
        .files
        .first()
        .map(|file| file.total)
        .unwrap_or(1)
        .max(1) as f64;
    let done = state
        .files
        .iter()
        .filter(|file| file.status.is_some())
        .count() as f64;
    let current = state.files.iter().rev().any(|file| file.status.is_none());
    let within = match (current, state.stage) {
        (true, Some(stage)) => match stage {
            StageName::Analysing => 0.12,
            StageName::Searching => 0.45,
            StageName::Encoding => 0.75,
            StageName::Verifying => 0.92,
        },
        (true, None) => 0.04,
        (false, _) => 1.0,
    };
    ((done + within) / total).clamp(0.0, 1.0)
}

fn stage_label(stage: StageName) -> &'static str {
    match stage {
        StageName::Analysing => "Analysing",
        StageName::Searching => "Searching",
        StageName::Encoding => "Encoding",
        StageName::Verifying => "Verifying",
    }
}

fn policy_label(policy: &PolicyChoice) -> &'static str {
    match policy {
        PolicyChoice::Auto => "auto",
        PolicyChoice::Document => "document",
        PolicyChoice::Photo => "photo",
    }
}

fn parse_policy(text: &str) -> Option<PolicyChoice> {
    match text.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(PolicyChoice::Auto),
        "document" => Some(PolicyChoice::Document),
        "photo" => Some(PolicyChoice::Photo),
        _ => None,
    }
}

fn launch_paths(launch: &Launch) -> Vec<PathBuf> {
    match launch {
        Launch::Request(request) => request.paths.clone(),
        Launch::Preset { paths, .. } | Launch::Custom { paths, .. } => paths.clone(),
    }
}

/// Reveal the produced file in the OS file manager. `explorer /select,` on
/// Windows, `xdg-open` on the parent directory elsewhere. Failure is benign:
/// it must never affect the job's exit code.
pub fn open_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let parent = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
}

fn main() {
    // Must precede every other Slint API call: the software renderer avoids
    // GPU surface initialization on the cold-start path.
    std::env::set_var("SLINT_BACKEND", "winit-software");

    debug_assert_eq!(CHECKPOINTS.len(), 6);
    let trace = Trace::new(SystemClock, std::env::var_os("BIC_TRACE").is_some());
    trace.checkpoint("main");

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Schema/JSON errors exit here, before any Slint component exists.
    let launch = match argv::parse(&args) {
        Ok(launch) => launch,
        Err(err) => {
            eprintln!("bic-gui: {err:#}");
            std::process::exit(2);
        }
    };
    // Design §6: `args` is the checkpoint after argv/request parse and the
    // schema check, not merely after reading the OS argument vector.
    trace.checkpoint("args");
    let config_dir = config::config_dir();
    let config = Rc::new(RefCell::new(Config::load(&config_dir)));
    let paths = Rc::new(RefCell::new(launch_paths(&launch)));
    let (info_tx, info_rx) = mpsc::channel::<String>();
    let info_rx = Rc::new(RefCell::new(info_rx));
    spawn_info_probe(paths.borrow().clone(), info_tx.clone());

    let mut view = state::initial_view(&launch);
    view.file_info = "Reading selection…".into();
    view.target_bytes = target_for_view(&launch, &config.borrow());
    view.selected_name = paths
        .borrow()
        .first()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    if let Launch::Custom { allow_lower, .. } = &launch {
        view.allow_lower = *allow_lower;
    }

    let app = AppWindow::new().expect("bic-gui: cannot create window");
    trace.checkpoint("ui");

    bind_custom_inputs(&app, &view, &config.borrow());
    app.show().expect("bic-gui: cannot show window");
    trace.checkpoint("surface");

    // One repeating UI timer drains every GUI-bound channel. The drop channel
    // carries whole `Vec<PathBuf>` batches from the Win32 callback; bounding it
    // keeps that callback non-blocking. Neither the fold nor the binding step
    // needs to change for a second `sync_channel`.
    let (progress_tx, progress_rx) = mpsc::sync_channel(256);
    let progress_rx = Rc::new(RefCell::new(progress_rx));
    let (drop_tx, drop_rx) = mpsc::sync_channel::<Vec<PathBuf>>(16);
    let drop_rx = Rc::new(RefCell::new(drop_rx));
    // Slint may not have created the native window at the 1 ms checkpoint;
    // the 16 ms pump retries installation for a bounded number of ticks.
    let drop_installer = Rc::new(RefCell::new(drop::Installer::new(drop_tx)));
    let ui_state = Rc::new(RefCell::new(UiState {
        view,
        final_report: None,
        job_active: false,
    }));
    // Held so a single-shot timer is not dropped before it fires; replaced
    // (cancelling the old one) whenever a new job starts.
    let auto_close = Rc::new(RefCell::new(None::<Timer>));
    let job_slot = Rc::new(RefCell::new(None::<job::JobHandle>));
    // Cross-process single-instance lock, held for the UI lifetime once a
    // job has taken it.
    let lock = Rc::new(LockState {
        instance: Rc::new(RefCell::new(None::<InstanceGuard>)),
        pending: Rc::new(RefCell::new(None::<Launch>)),
        wait: Rc::new(RefCell::new(LockWait::default())),
    });

    let pump_state = ui_state.clone();
    let pump_rx = progress_rx.clone();
    let pump_app = app.as_weak();
    let pump_auto_close = auto_close.clone();
    // Dropped files start a job directly, so the pump needs the same inputs
    // as the first-frame worker start.
    let pump_drop_rx = drop_rx.clone();
    let pump_drop_installer = drop_installer.clone();
    let pump_drop_config = config.clone();
    let pump_drop_tx = progress_tx.clone();
    let pump_drop_slot = job_slot.clone();
    let pump_info_rx = info_rx.clone();
    let pump_lock = lock.clone();
    let pump_timer = Timer::default();
    pump_timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        // Retry the native drop hook until it installs or the bounded attempts
        // run out; `Installer` logs once on exhaustion and then goes idle.
        {
            let mut installer = pump_drop_installer.borrow_mut();
            if let Some(app) = pump_app.upgrade() {
                installer.tick(app.window());
            }
        }
        // Drain outside the UI-state borrow: `start_job` resets the per-job
        // view and the terminal report before it spawns the worker.
        let mut dropped = Vec::new();
        {
            let rx = pump_drop_rx.borrow_mut();
            while let Ok(paths) = rx.try_recv() {
                dropped.push(paths);
            }
        }
        for paths in dropped {
            if paths.is_empty() {
                continue;
            }
            // Same unattended mapping as `--preset`: the saved target and
            // policy, started immediately. Dropping never opens Custom.
            let target = parse_target(&pump_drop_config.borrow().last_custom_target)
                .unwrap_or(job::DEFAULT_TARGET);
            if let Some(app) = pump_app.upgrade() {
                start_job(
                    Launch::Preset { target, paths },
                    &pump_drop_config.borrow(),
                    &pump_drop_tx,
                    &pump_drop_slot,
                    &pump_state,
                    &app,
                    &pump_lock,
                );
            }
        }

        // Instance-lock wait: a launch parked in `lock.pending` retries at
        // most once per tick (the pump ticks every 16 ms); the parked
        // launch starts as soon as the lock is free, and is dropped after
        // 120 s.
        if pump_lock.pending.borrow().is_some() {
            if pump_lock.instance.borrow().is_none() {
                if let Ok(Some(guard)) = InstanceGuard::try_acquire_at(default_lock_path()) {
                    // The lock is free now: keep the guard for the UI
                    // lifetime and start the parked launch.
                    *pump_lock.instance.borrow_mut() = Some(guard);
                    if let Some(app) = pump_app.upgrade() {
                        let launch = pump_lock.pending.borrow_mut().take();
                        if let Some(launch) = launch {
                            start_job(
                                launch,
                                &pump_drop_config.borrow(),
                                &pump_drop_tx,
                                &pump_drop_slot,
                                &pump_state,
                                &app,
                                &pump_lock,
                            );
                        }
                    }
                    // The wait is over; forget its anchor.
                    pump_lock.wait.borrow_mut().end();
                }
            }
            if pump_lock
                .wait
                .borrow()
                .since
                .is_some_and(|since| since.elapsed() >= LOCK_WAIT_TIMEOUT)
            {
                // Give up: drop the parked launch.
                *pump_lock.pending.borrow_mut() = None;
                *pump_lock.wait.borrow_mut() = LockWait {
                    since: None,
                    abandoned: true,
                };
            }
        }

        let mut info_text = None;
        {
            let rx = pump_info_rx.borrow_mut();
            while let Ok(text) = rx.try_recv() {
                info_text = Some(text);
            }
        }
        let mut state = pump_state.borrow_mut();
        if let Some(text) = info_text {
            state.view.file_info = text;
        }
        let had_auto_close = state
            .view
            .result
            .as_ref()
            .map(|result| result.auto_close)
            .unwrap_or(false);
        drain_progress(&mut pump_rx.borrow_mut(), &mut state);
        let now_auto_close = state
            .view
            .result
            .as_ref()
            .map(|result| result.auto_close)
            .unwrap_or(false);
        if let Some(app) = pump_app.upgrade() {
            sync_window(&app, &state.view);
            // `sync_window` recomputes the stage text from the view each
            // tick, so re-apply the instance-lock wait on top of it.
            if pump_lock.pending.borrow().is_some() {
                app.set_stage_text("Another compression is running. Waiting…".into());
            } else if pump_lock.wait.borrow().abandoned {
                app.set_stage_text(
                    "Another compression is still running. Try again in a moment.".into(),
                );
            }
            // A launch parked on the instance lock keeps the Compress
            // button disabled until the wait ends.
            app.set_lock_waiting(pump_lock.pending.borrow().is_some());
            if !had_auto_close && now_auto_close {
                let weak = app.as_weak();
                let timer = Timer::default();
                timer.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(1_200),
                    move || {
                        if let Some(app) = weak.upgrade() {
                            let _ = app.hide();
                        }
                    },
                );
                // Dropping the stored Timer on restart cancels the pending
                // close, so a second job is never closed by the first one.
                *pump_auto_close.borrow_mut() = Some(timer);
            }
        }
    });

    trace.checkpoint("frame_submit");
    let first_frame_trace = trace.clone();
    let timer_app = app.as_weak();
    let frame_job_slot = job_slot.clone();
    let frame_ui = ui_state.clone();
    let frame_config = config.clone();
    let frame_tx = progress_tx.clone();
    let frame_launch = launch.clone();
    let frame_lock = lock.clone();
    let frame_unattended = is_unattended(&frame_launch);
    Timer::single_shot(Duration::from_millis(1), move || {
        first_frame_trace.checkpoint("frame_present");
        if let Some(app) = timer_app.upgrade() {
            sync_window(&app, &frame_ui.borrow().view);
            // Drop-hook installation is retried from the 16 ms pump: the
            // native handle may not exist yet at this first-frame checkpoint.
        }
        // Engine work is spawned here and nowhere before this checkpoint.
        // Custom mode waits for Compress so the user can choose a target and
        // policy; `--request` and `--preset` are unattended and start at once.
        if frame_unattended {
            if let Some(app) = timer_app.upgrade() {
                start_job(
                    frame_launch,
                    &frame_config.borrow(),
                    &frame_tx,
                    &frame_job_slot,
                    &frame_ui,
                    &app,
                    &frame_lock,
                );
            }
        }
    });

    let cancel_ui = ui_state.clone();
    let cancel_slot = job_slot.clone();
    let cancel_app = app.as_weak();
    app.on_cancel_requested(move || {
        let active = cancel_ui.borrow().job_active;
        let latched = {
            let mut ui = cancel_ui.borrow_mut();
            state::request_cancel(&mut ui.view, active)
        };
        if !latched {
            // No worker to cancel (Custom before Compress, or a finished
            // result): dismiss the window rather than latching "Stopping…"
            // with no Finished to clear it.
            if let Some(app) = cancel_app.upgrade() {
                let _ = app.hide();
            }
            return;
        }
        if let Some(handle) = cancel_slot.borrow().as_ref() {
            handle.cancel.cancel();
        }
        // `result` and `final_report` stay untouched: only Progress::Finished
        // may claim completion and decide the exit code.
    });

    let harder_app = app.as_weak();
    let harder_ui = ui_state.clone();
    app.on_try_harder_requested(move || {
        let view = harder_ui.borrow().view.clone();
        if let Some(app) = harder_app.upgrade() {
            // A bare byte count is a parse_target size form and round-trips
            // exactly, unlike the decimal label used for the initial prefill.
            let (value, unit) = target_display(view.target_bytes);
            app.set_target_text(value.into());
            app.set_unit_text(unit.into());
            app.set_allow_lower(true);
            app.set_custom_visible(true);
        }
        let mut ui = harder_ui.borrow_mut();
        ui.view.allow_lower = true;
        ui.view.custom_visible = true;
        // The unreachable result row has done its job; replace it with the
        // Custom panel instead of showing two Cancel buttons at once.
        ui.view.try_harder = false;
        ui.view.interactive = true;
        // §7.4: open Custom and wait for Compress; this callback never starts
        // a job. Compress applies the same Launch::Custom mapping.
    });

    // Accept the measured suggestion as an ordinary Custom retry at acceptable
    // quality. "Try harder…" remains the separate lower-quality path.
    let suggest_app = app.as_weak();
    let suggest_ui = ui_state.clone();
    app.on_use_suggestion_requested(move || {
        let Some(target) = suggest_ui.borrow().view.suggested_target else {
            return;
        };
        if let Some(app) = suggest_app.upgrade() {
            let (value, unit) = target_display(target);
            app.set_target_text(value.into());
            app.set_unit_text(unit.into());
            app.set_allow_lower(false);
            app.set_custom_visible(true);
        }
        let mut ui = suggest_ui.borrow_mut();
        ui.view.target_bytes = target;
        ui.view.allow_lower = false;
        ui.view.custom_visible = true;
        ui.view.try_harder = false;
        ui.view.interactive = true;
        // Clearing the source also hides the row on the next pump tick.
        ui.view.suggested_target = None;
    });

    // Switching units converts the visible number instead of the underlying
    // target; Compress still decides the exact byte count.
    let unit_app = app.as_weak();
    app.on_unit_requested(move |unit| {
        let Some(app) = unit_app.upgrade() else {
            return;
        };
        let unit = unit.to_string();
        let old_unit: String = app.get_unit_text().into();
        let value: String = app.get_target_text().into();
        if let Some(bytes) = numeric_bytes(&value, unit_multiplier(&old_unit)) {
            let converted = bytes as f64 / unit_multiplier(&unit) as f64;
            app.set_target_text(
                format!("{converted:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .into(),
            );
        }
        app.set_unit_text(unit.into());
    });

    // Add files to an open Custom panel. The native dialog is cross-platform
    // through rfd; the probe runs off the UI thread so large PDFs stay smooth.
    let add_app = app.as_weak();
    let add_paths = paths.clone();
    let add_ui = ui_state.clone();
    let add_tx = info_tx.clone();
    app.on_add_files_requested(move || {
        let Some(app) = add_app.upgrade() else {
            return;
        };
        let picked = rfd::FileDialog::new()
            .add_filter("Supported files", &["pdf", "jpg", "jpeg", "png", "webp"])
            .pick_files();
        let Some(picked) = picked else {
            return;
        };
        if picked.is_empty() {
            return;
        }
        add_paths.borrow_mut().extend(picked);
        let snapshot = add_paths.borrow().clone();
        if let Some(first) = snapshot.first() {
            let name = first
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| first.to_string_lossy().into_owned());
            add_ui.borrow_mut().view.selected_name = Some(name.clone());
            app.set_file_name(name.into());
        }
        add_ui.borrow_mut().view.file_info = "Reading selection…".into();
        spawn_info_probe(snapshot, add_tx.clone());
    });

    let compress_app = app.as_weak();
    let compress_ui = ui_state.clone();
    let compress_paths = paths.clone();
    let compress_config = config.clone();
    let compress_dir = config_dir.clone();
    let compress_tx = progress_tx.clone();
    let compress_slot = job_slot.clone();
    let compress_auto_close = auto_close.clone();
    let compress_lock = lock.clone();
    app.on_compress_requested(move || {
        let Some(app) = compress_app.upgrade() else {
            return;
        };
        if compress_paths.borrow().is_empty() {
            return;
        }
        let raw_value: String = app.get_target_text().into();
        let unit: String = app.get_unit_text().into();
        // A plain number is interpreted in the selected decimal unit; a value
        // that already carries a suffix still goes through parse_target as-is.
        let raw_target = numeric_bytes(&raw_value, unit_multiplier(&unit))
            .map(|bytes| bytes.to_string())
            .unwrap_or(raw_value);
        let target = match parse_target(&raw_target) {
            Ok(target) => target,
            Err(err) => {
                // Keep the Custom panel open so the user can correct the
                // input; parse_target enforces the 10,000-byte floor.
                eprintln!("bic-gui: invalid target: {err:#}");
                return;
            }
        };
        let raw_policy: String = app.get_policy_text().into();
        let allow_lower = app.get_allow_lower();
        {
            let mut config = compress_config.borrow_mut();
            config.last_custom_target = raw_target;
            if let Some(policy) = parse_policy(&raw_policy) {
                config.policy = policy;
            }
            if let Err(err) = config.save(&compress_dir) {
                eprintln!("bic-gui: cannot save config: {err:#}");
            }
        }
        // The pinned Try harder mapping also builds the Custom launch from the
        // target and the (prefilled) allow-lower toggle; Compress honours the
        // user's current checkbox value.
        let mut mapping_view = compress_ui.borrow().view.clone();
        mapping_view.target_bytes = target;
        let mut launch = state::try_harder_launch(&mapping_view, &compress_paths.borrow());
        if let Launch::Custom {
            allow_lower: flag, ..
        } = &mut launch
        {
            *flag = allow_lower;
        }
        *compress_auto_close.borrow_mut() = None;
        start_job(
            launch,
            &compress_config.borrow(),
            &compress_tx,
            &compress_slot,
            &compress_ui,
            &app,
            &compress_lock,
        );
    });

    let folder_ui = ui_state.clone();
    app.on_show_in_folder_requested(move || {
        let ui = folder_ui.borrow();
        if !ui.view.show_folder {
            return;
        }
        let path = ui
            .view
            .output_path
            .clone()
            .or_else(|| ui.view.files.first().map(|file| PathBuf::from(&file.name)));
        if let Some(path) = path {
            open_in_folder(&path);
        }
    });

    app.run().expect("bic-gui: event loop failed");
    pump_timer.stop();
    *auto_close.borrow_mut() = None;
    // Catch anything emitted between the last tick and the window closing, so
    // a job that finished just before shutdown still gets its real exit code.
    drain_progress(&mut progress_rx.borrow_mut(), &mut ui_state.borrow_mut());
    let code = {
        let mut ui = ui_state.borrow_mut();
        match ui.final_report.take() {
            Some(report) => {
                // Finished was drained, so the worker has stopped sending and
                // joining cannot block on the bounded channel.
                if let Some(handle) = job_slot.borrow_mut().as_mut() {
                    handle.join();
                }
                job::exit_code(&report)
            }
            None => {
                // Closed before the job finished: stop at the next checkpoint.
                // Joining here could deadlock a worker still blocked in send,
                // so let process exit reap it instead.
                if let Some(handle) = job_slot.borrow().as_ref() {
                    handle.cancel.cancel();
                }
                3
            }
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bic_ipc::{Action, Origin, Request, SCHEMA};
    use std::path::PathBuf;

    fn custom_request(show_custom_ui: bool) -> Launch {
        Launch::Request(Request {
            schema: SCHEMA,
            action: Action::Custom,
            target_bytes: 1_048_576,
            policy: PolicyChoice::Auto,
            paths: vec![PathBuf::from("a.png")],
            origin: Origin::WinShell,
            show_custom_ui,
        })
    }

    #[test]
    fn custom_request_waits_for_compress() {
        assert!(!is_unattended(&custom_request(true)));
        assert!(is_unattended(&custom_request(false)));
        assert!(!is_unattended(&Launch::Custom {
            paths: vec![PathBuf::from("a.png")],
            target: None,
            allow_lower: false,
        }));
        assert!(is_unattended(&Launch::Preset {
            target: 512_000,
            paths: vec![PathBuf::from("a.png")],
        }));
    }

    #[test]
    fn custom_request_prefills_its_target() {
        let config = Config::default();
        assert_eq!(target_for_view(&custom_request(true), &config), 1_048_576);
    }

    #[test]
    fn progress_advances_only_on_reported_stages() {
        let mut view = ViewState::default();
        view.files.push(state::FileView {
            index: 0,
            total: 1,
            name: "a.pdf".into(),
            status: None,
        });
        assert_eq!(progress_value(&view), 0.04);
        for (stage, expected) in [
            (StageName::Analysing, 0.12),
            (StageName::Searching, 0.45),
            (StageName::Encoding, 0.75),
            (StageName::Verifying, 0.92),
        ] {
            view.stage = Some(stage);
            assert_eq!(progress_value(&view), expected);
        }
        view.result = Some(state::ResultView {
            reached_all: true,
            summary: "Compressed 1 of 1 files.".into(),
            auto_close: true,
        });
        assert_eq!(progress_value(&view), 1.0);
    }

    #[test]
    fn unit_selector_round_trips_through_parse_target() {
        for bytes in [10_000u64, 512_000, 1_048_576, 2_097_152, 94_371_840] {
            let (value, unit) = target_display(bytes);
            let composed = numeric_bytes(&value, unit_multiplier(unit))
                .expect("displayed value must parse")
                .to_string();
            let parsed = parse_target(&composed).expect("frozen parser must accept composed text");
            assert!(
                parsed.abs_diff(bytes) <= bytes / 1000 + 1,
                "{bytes} -> {parsed}"
            );
        }
        assert_eq!(numeric_bytes("40", 1_000_000), Some(40_000_000));
        assert_eq!(numeric_bytes("1,5", 1_000_000), Some(1_500_000));
        assert_eq!(numeric_bytes("512", 1_000), Some(512_000));
        assert_eq!(numeric_bytes("", 1_000), None);
        // A value that already carries a suffix is left to parse_target.
        assert_eq!(numeric_bytes("1 MB", 1_000), None);
    }
}
