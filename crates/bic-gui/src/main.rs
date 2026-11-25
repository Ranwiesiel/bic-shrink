mod trace;

slint::include_modules!();

use slint::ComponentHandle;
use std::time::Duration;
use trace::{SystemClock, Trace, CHECKPOINTS};

fn main() {
    // Must precede every other Slint API call: the software renderer avoids
    // GPU surface initialization on the cold-start path.
    std::env::set_var("SLINT_BACKEND", "winit-software");

    debug_assert_eq!(CHECKPOINTS.len(), 6);
    let trace = Trace::new(SystemClock, std::env::var_os("BIC_TRACE").is_some());
    trace.checkpoint("main");

    // Task 6 replaces this marker with argv/request parsing.
    trace.checkpoint("args");

    let app = AppWindow::new().expect("bic-gui: cannot create window");
    trace.checkpoint("ui");

    app.show().expect("bic-gui: cannot show window");
    trace.checkpoint("surface");

    trace.checkpoint("frame_submit");
    let first_frame_trace = trace.clone();
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        first_frame_trace.checkpoint("frame_present");
        // Task 7 starts the worker here and Task 9 installs the drop hook;
        // no engine work is allowed before this checkpoint.
    });

    app.run().expect("bic-gui: event loop failed");
}
