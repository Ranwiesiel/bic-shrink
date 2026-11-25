mod argv;
mod config;
mod state;
mod trace;

slint::include_modules!();

use bic_core::exec::StageName;
use slint::ComponentHandle;
use state::ViewState;
use std::time::Duration;
use trace::{SystemClock, Trace, CHECKPOINTS};

/// Copy a `ViewState` into the Slint properties. The event fold stays pure;
/// Task 7's timer will call this with accumulated state after draining each
/// `Progress` batch. Crate-visible so that pump can reuse it directly.
pub(crate) fn sync_window(app: &AppWindow, state: &ViewState) {
    app.set_file_name(
        state
            .files
            .first()
            .map(|file| file.name.as_str())
            .unwrap_or("")
            .into(),
    );
    // Keep Slint's "Starting…" default until a stage is actually reported.
    if let Some(stage) = state.stage {
        app.set_stage_text(stage_label(stage).into());
    }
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
    let _launch = match argv::parse(&args) {
        Ok(launch) => launch,
        Err(err) => {
            eprintln!("bic-gui: {err:#}");
            std::process::exit(2);
        }
    };

    let app = AppWindow::new().expect("bic-gui: cannot create window");
    trace.checkpoint("ui");

    app.show().expect("bic-gui: cannot show window");
    trace.checkpoint("surface");

    trace.checkpoint("frame_submit");
    let first_frame_trace = trace.clone();
    let timer_app = app.as_weak();
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        first_frame_trace.checkpoint("frame_present");
        // No channel pump exists until Task 7, so bind the initial state once
        // here, inside the existing first-frame callback path.
        if let Some(app) = timer_app.upgrade() {
            sync_window(&app, &ViewState::default());
        }
        // Task 7 starts the worker here and Task 9 installs the drop hook;
        // no engine work is allowed before this checkpoint.
    });

    app.run().expect("bic-gui: event loop failed");
}
