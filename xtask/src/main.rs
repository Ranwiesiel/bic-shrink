//! std-only development task runner.
//!
//! `bench-cold-start` is registered here as a skeleton; Task 10 installs the
//! real process launcher behind the same command name.

/// Number of cold-start launches used by the benchmark.
pub const LAUNCHES_DEFAULT: usize = 50;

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

fn print_help() {
    println!("xtask - std-only development tasks");
    println!();
    println!("USAGE:");
    println!("    cargo xtask <COMMAND>");
    println!();
    println!("COMMANDS:");
    println!("    bench-cold-start    Measure cold start across {LAUNCHES_DEFAULT} launches");
    println!("    --help              Print this help");
}

fn bench_cold_start() {
    // Task 10 replaces this branch with the launcher. The parsed-results
    // contract stays visible here so the eventual output has a fixed shape.
    println!("bench-cold-start: launcher pending (Task 10); no processes started.");
    println!("parsed results: nearest-rank p50/p95 over {LAUNCHES_DEFAULT} launches,");
    println!("from `BIC_TRACE frame_present <n>us` lines on each child's stderr.");
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match args.first().map(String::as_str) {
        Some("bench-cold-start") => bench_cold_start(),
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
}
