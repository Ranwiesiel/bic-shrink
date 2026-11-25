mod argv;
mod config;
mod job;
mod state;
mod trace;

slint::include_modules!();

use bic_core::exec::{Progress, StageName};
use bic_core::report::JobReport;
use slint::{ComponentHandle, Timer, TimerMode};
use state::ViewState;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;
use trace::{SystemClock, Trace, CHECKPOINTS};

/// State owned by the UI thread. The pump folds channels into `view` and
/// stores the terminal report for the process exit code; `sync_window` reads
/// only `view`, so Task 9 can add its channel without touching either side.
#[derive(Default)]
struct UiState {
    view: ViewState,
    final_report: Option<JobReport>,
}

/// Copy a `ViewState` into the Slint properties. The event fold stays pure;
/// the timer calls this with accumulated state after draining each `Progress`
/// batch. Crate-visible so the pump can reuse it directly.
pub(crate) fn sync_window(app: &AppWindow, state: &ViewState) {
    app.set_file_name(
        state
            .files
            .first()
            .map(|file| file.name.as_str())
            .unwrap_or("")
            .into(),
    );
    // A new file clears the previous file's stage; restore the initial label
    // instead of leaving a stale "Verifying" on screen.
    app.set_stage_text(
        match state.stage {
            Some(stage) => stage_label(stage),
            None => "Starting…",
        }
        .into(),
    );
    app.set_warning_text(state.warning.as_deref().unwrap_or("").into());
    app.set_try_harder_visible(state.try_harder);
    app.set_custom_visible(state.custom_visible);
    app.set_stopping(state.stopping);
    app.set_allow_lower(state.allow_lower);
    // An unreachable message and a §7.5 warning can be visible at once: the
    // warning owns `warning-text`, so the closest-achievable text goes here.
    let result_text = state
        .unreachable_text
        .as_deref()
        .or_else(|| state.result.as_ref().map(|result| result.summary.as_str()))
        .unwrap_or("");
    app.set_result_text(result_text.into());
    app.set_show_folder_visible(state.show_folder);
    if state.target_bytes > 0 {
        app.set_target_text(target_label(state.target_bytes).into());
    }
    // `policy-text` is a user input owned by Custom mode (Task 8); leave the
    // Slint default ("auto") intact here.
}

/// Drain one channel in emission order into the shared UI state. The timer
/// and the shutdown path both use this, so a second channel (Task 9's drop
/// paths) only needs another call here and in the timer closure.
fn drain_progress(rx: &mut mpsc::Receiver<Progress>, ui: &mut UiState) {
    // `try_recv` preserves emission order. Fold the whole batch before the
    // caller binds it to Slint: that is what keeps a §7.5 Warning visible
    // before and through Encoding and never shows an intermediate stage alone.
    while let Ok(event) = rx.try_recv() {
        if let Progress::Finished(report) = &event {
            ui.final_report = Some(report.clone());
        }
        state::apply(&mut ui.view, event);
    }
}

fn stage_label(stage: StageName) -> &'static str {
    match stage {
        StageName::Analysing => "Analysing",
        StageName::Searching => "Searching",
        StageName::Encoding => "Encoding",
        StageName::Verifying => "Verifying",
    }
}

fn target_label(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else {
        format!("{} KB", (bytes as f64 / 1_000.0).round() as u64)
    }
}

fn main() {
    // Must precede every other Slint API call: the software renderer avoids
    // GPU surface initialization on the cold-start path.
    std::env::set_var("SLINT_BACKEND", "winit-software");

    debug_assert_eq!(CHECKPOINTS.len(), 6);
    let trace = Trace::new(SystemClock, std::env::var_os("BIC_TRACE").is_some());
    trace.checkpoint("main");

    trace.checkpoint("args");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Schema/JSON errors exit here, before any Slint component exists.
    let launch = match argv::parse(&args) {
        Ok(launch) => launch,
        Err(err) => {
            eprintln!("bic-gui: {err:#}");
            std::process::exit(2);
        }
    };
    let config = config::Config::load(&config::config_dir());

    let app = AppWindow::new().expect("bic-gui: cannot create window");
    trace.checkpoint("ui");

    app.show().expect("bic-gui: cannot show window");
    trace.checkpoint("surface");

    // One repeating UI timer drains every GUI-bound channel. Task 9 adds the
    // drop-path receiver in this same closure; neither the fold nor the
    // binding step needs to change for a second `sync_channel`.
    let (progress_tx, progress_rx) = mpsc::sync_channel(256);
    let progress_rx = Rc::new(RefCell::new(progress_rx));
    let ui_state = Rc::new(RefCell::new(UiState::default()));
    let pump_state = ui_state.clone();
    let pump_rx = progress_rx.clone();
    let pump_app = app.as_weak();
    let pump_timer = Timer::default();
    pump_timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        let mut state = pump_state.borrow_mut();
        drain_progress(&mut pump_rx.borrow_mut(), &mut state);
        if let Some(app) = pump_app.upgrade() {
            sync_window(&app, &state.view);
        }
    });

    trace.checkpoint("frame_submit");
    let first_frame_trace = trace.clone();
    let timer_app = app.as_weak();
    let job_slot = Rc::new(RefCell::new(None::<job::JobHandle>));
    let frame_job_slot = job_slot.clone();
    Timer::single_shot(Duration::from_millis(1), move || {
        first_frame_trace.checkpoint("frame_present");
        if let Some(app) = timer_app.upgrade() {
            sync_window(&app, &ViewState::default());
        }
        // No engine work exists on any other path: the worker is spawned here
        // and nowhere before this checkpoint.
        match job::start(launch, &config, progress_tx) {
            Ok(handle) => *frame_job_slot.borrow_mut() = Some(handle),
            Err(err) => eprintln!("bic-gui: cannot start job: {err:#}"),
        }
    });

    app.run().expect("bic-gui: event loop failed");
    pump_timer.stop();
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
