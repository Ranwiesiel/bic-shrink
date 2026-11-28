//! Startup checkpoints, written to stderr when `BIC_TRACE` is set.
//!
//! A disabled `Trace` still returns elapsed microseconds from `checkpoint`
//! (the bench needs the value only when tracing is on, but keeping the
//! computation unconditional keeps the injected-clock tests meaningful).

pub const CHECKPOINTS: [&str; 6] = [
    "main",
    "args",
    "ui",
    "surface",
    "frame_submit",
    "frame_present",
];

pub trait Clock {
    fn micros(&self) -> u64;
}

#[derive(Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn micros(&self) -> u64 {
        // A monotonic epoch keeps checkpoints ordered even if the wall clock
        // is adjusted while the process is starting.
        static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        EPOCH
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_micros() as u64
    }
}

#[derive(Clone)]
pub struct Trace<C: Clock> {
    clock: C,
    start: u64,
    enabled: bool,
}

impl<C: Clock> Trace<C> {
    pub fn new(clock: C, enabled: bool) -> Self {
        let start = clock.micros();
        Self {
            clock,
            start,
            enabled,
        }
    }

    /// Returns microseconds since construction and prints a machine-parseable
    /// line when tracing is enabled.
    pub fn checkpoint(&self, name: &'static str) -> u64 {
        let micros = self.clock.micros().saturating_sub(self.start);
        if self.enabled {
            eprintln!("{}", format_line(name, micros));
        }
        micros
    }
}

pub fn format_line(name: &str, micros: u64) -> String {
    format!("BIC_TRACE {name} {micros}us")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Clone)]
    struct FakeClock {
        micros: Cell<u64>,
    }

    impl Clock for FakeClock {
        fn micros(&self) -> u64 {
            let value = self.micros.get();
            self.micros.set(value + 1000);
            value
        }
    }

    #[test]
    fn deltas_are_monotonic_and_lines_are_named() {
        assert_eq!(
            CHECKPOINTS,
            [
                "main",
                "args",
                "ui",
                "surface",
                "frame_submit",
                "frame_present"
            ]
        );

        let trace = Trace::new(
            FakeClock {
                micros: Cell::new(1000),
            },
            false,
        );
        let mut previous = 0;
        for name in CHECKPOINTS {
            let micros = trace.checkpoint(name);
            assert!(
                micros > previous,
                "{name} delta {micros} must exceed previous {previous}"
            );
            previous = micros;
        }
    }

    #[test]
    fn trace_line_format_is_machine_parseable() {
        assert_eq!(
            format_line("frame_present", 12345),
            "BIC_TRACE frame_present 12345us"
        );
    }
}
