//! Sequential job runner: probe → classify → search → encode → write → report.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::image::png::PngRung;
use crate::image::{decode, encode_png, flatten_on_white, ladder, Decoded, ImageProbe};
use crate::output::{is_writable_dir, write_atomic, NameAllocator};
use crate::pdf::compress_pdf;
use crate::pdf::merge::merge_images_to_pdf_outcome;
use crate::policy::{classify, policy_for, policy_lower, Class, Policy};
use crate::probe::{probe_bytes, Kind, Probe};
use crate::report::{FileReport, JobReport, Params, PolicyChoice, Status, Warning, SCHEMA};
use crate::search::{converge, SearchCfg, SearchError, SizeProbe};

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Private sentinel: `search.rs` keeps its API, but an encode probe can fail
/// with this error and the engine can downcast it back to a cancellation
/// instead of treating it as a generic encoder failure.
#[derive(Debug)]
pub(crate) struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for Cancelled {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageName {
    Analysing,
    Searching,
    Encoding,
    Verifying,
}

#[derive(Debug)]
pub enum Progress {
    FileStarted {
        index: usize,
        total: usize,
        path: PathBuf,
    },
    /// Probe-derived warnings, announced before any decoding/encoding starts so
    /// an unattended UI can surface §7.5 warnings before the job runs. The
    /// frozen v1 `JobReport` schema is unchanged: these also stay on
    /// `FileReport.warnings` even when a later path check fails the file.
    Warning {
        index: usize,
        warnings: Vec<Warning>,
    },
    Stage {
        index: usize,
        stage: StageName,
    },
    FileFinished {
        index: usize,
        report: FileReport,
    },
    Finished(JobReport),
}

#[derive(Debug, Clone)]
pub struct JobOptions {
    pub target: u64,
    pub policy: PolicyChoice,
    pub allow_lower: bool,
    pub out_dir: Option<PathBuf>,
}

/// A `SizeProbe` over the discrete PNG rung ladder (controller ruling 7).
///
/// `converge` speaks in continuous `(q, scale)`; PNG can only encode at the
/// discrete rungs. The requested scale is rounded *down* to a rung, but never
/// below the class's `s_floor` — the ladder has an explicit floor rung so the
/// search's quality promise is not broken by the adapter.
struct PngProbe {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    class: Class,
    floor: f32,
    rungs: Vec<PngRung>,
    last: Option<(PngRung, Vec<u8>)>,
}

impl PngProbe {
    fn new(decoded: &Decoded, class: Class, floor: f32) -> Self {
        Self {
            rgba: decoded.rgba.clone(),
            w: decoded.w,
            h: decoded.h,
            class,
            floor,
            rungs: ladder(class),
            last: None,
        }
    }

    fn select(&self, q: u8, scale: f32) -> anyhow::Result<PngRung> {
        const EPS: f32 = 1e-6;
        // Clamping up keeps the chosen rung <= the requested scale (so the
        // certified budget still holds) while never crossing the floor.
        let requested = scale.max(self.floor);
        let eligible: Vec<PngRung> = self
            .rungs
            .iter()
            .copied()
            .filter(|r| r.scale + EPS >= self.floor && r.scale <= requested + EPS)
            .collect();
        let best = eligible.iter().map(|r| r.scale).fold(0.0f32, f32::max);
        anyhow::ensure!(
            best > 0.0,
            "no PNG rung between floor {} and scale {}",
            self.floor,
            scale
        );

        let at_best: Vec<PngRung> = eligible
            .iter()
            .copied()
            .filter(|r| (r.scale - best).abs() < EPS)
            .collect();
        // Photo ladders are lossless-only; Document maps quality onto the
        // palette rungs. Falling back to lossless keeps every band satisfiable.
        let wanted = if self.class == Class::Photo {
            None
        } else {
            colour_rung(q)
        };
        at_best
            .iter()
            .copied()
            .find(|r| r.max_colors == wanted)
            .or_else(|| at_best.iter().copied().find(|r| r.max_colors.is_none()))
            .ok_or_else(|| anyhow::anyhow!("no PNG rung at the requested colour depth"))
    }

    #[cfg(test)]
    fn selected_scale(&self) -> f32 {
        self.last.as_ref().expect("no probe recorded").0.scale
    }
}

/// Quality band → palette size (controller ruling: 100 lossless, 90=256,
/// 80=128, 70=64, 60=32, ≤50=16).
fn colour_rung(q: u8) -> Option<u16> {
    match q {
        100..=u8::MAX => None,
        90..=99 => Some(256),
        80..=89 => Some(128),
        70..=79 => Some(64),
        60..=69 => Some(32),
        _ => Some(16),
    }
}

impl SizeProbe for PngProbe {
    fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize> {
        let rung = self.select(q, scale)?;
        if let Some((cached, bytes)) = &self.last {
            if *cached == rung {
                return Ok(bytes.len());
            }
        }
        let bytes = encode_png(&self.rgba, self.w, self.h, &rung)?;
        let len = bytes.len();
        self.last = Some((rung, bytes));
        Ok(len)
    }
}

/// Unified handle for "the bytes of the last accepted `(q, scale)` probe".
trait EncoderProbe: SizeProbe {
    fn take_encoded(&mut self) -> Option<Vec<u8>>;
}

impl EncoderProbe for ImageProbe {
    fn take_encoded(&mut self) -> Option<Vec<u8>> {
        ImageProbe::take_encoded(self)
    }
}

impl EncoderProbe for PngProbe {
    fn take_encoded(&mut self) -> Option<Vec<u8>> {
        self.last.take().map(|(_, bytes)| bytes)
    }
}

/// Checks the token before every encode probe so one large file can be
/// cancelled mid-search, not just between files. Bytes still come from the
/// wrapped probe via `EncoderProbe`.
struct CancellingProbe<'a, P> {
    inner: P,
    cancel: &'a CancelToken,
}

impl<'a, P> CancellingProbe<'a, P> {
    fn new(inner: P, cancel: &'a CancelToken) -> Self {
        Self { inner, cancel }
    }
}

impl<P: SizeProbe> SizeProbe for CancellingProbe<'_, P> {
    fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(Cancelled.into());
        }
        self.inner.size(q, scale)
    }
}

impl<P: EncoderProbe> EncoderProbe for CancellingProbe<'_, P> {
    fn take_encoded(&mut self) -> Option<Vec<u8>> {
        self.inner.take_encoded()
    }
}

#[derive(Debug)]
enum JobError {
    Infeasible {
        min_achievable: usize,
    },
    // The frozen `FileReport` contract has no free-text reason field; any
    // encoder/I/O error maps to the explicit `Status::Failed` outcome.
    Other,
    /// Cooperative cancellation observed inside a file: no output is written
    /// and the frozen report vocabulary expresses this as `Status::Skipped`.
    Cancelled,
}

impl From<anyhow::Error> for JobError {
    fn from(err: anyhow::Error) -> Self {
        // anyhow's `downcast_ref` walks context wrappers, so a `Cancelled`
        // raised by a wrapped probe or by PDF tier 1 survives both
        // `anyhow::Context` and `SearchError::Probe`.
        if err.downcast_ref::<Cancelled>().is_some() {
            Self::Cancelled
        } else {
            Self::Other
        }
    }
}

/// Search, then hand the accepted point's bytes to the caller. Task 10's review
/// flagged that `take_encoded` returns the bytes of the *last* probed pair, so
/// the call is kept immediately after the accepted-point re-probe and never at
/// a call site that might have probed something else in between.
fn compress<P: EncoderProbe>(
    probe: &mut P,
    target: u64,
    cfg: &SearchCfg,
    index: usize,
    on: &mut dyn FnMut(Progress),
) -> Result<(Vec<u8>, u8, f32), JobError> {
    on(Progress::Stage {
        index,
        stage: StageName::Searching,
    });
    let outcome = match converge(probe, target_usize(target), cfg) {
        Ok(outcome) => outcome,
        Err(SearchError::Infeasible { min_achievable }) => {
            return Err(JobError::Infeasible { min_achievable });
        }
        Err(SearchError::Probe(e)) => return Err(e.into()),
    };
    // Announce encoding before the final work happens: WebP's method-6 encode
    // is performed inside `take_encoded`, so emitting this afterwards would
    // show the stage only once the bytes already exist.
    on(Progress::Stage {
        index,
        stage: StageName::Encoding,
    });
    // `converge` returns the size of the last *accepted* probe, but its final
    // call into the probe may have been a rejected (larger) candidate during
    // bisection or headroom recovery. Re-probe the exact accepted pair so the
    // encoder's memoised bytes are guaranteed to be the certified ones before
    // taking them (Task 10's open review ⚠️). A repeated pair hits the cache,
    // so this costs an encode only when the last probe was a different point.
    let accepted_size = probe.size(outcome.q, outcome.scale)?;
    debug_assert_eq!(accepted_size, outcome.bytes);
    let bytes = probe
        .take_encoded()
        .ok_or_else(|| anyhow::anyhow!("encoder produced no bytes for the accepted point"))?;
    Ok((bytes, outcome.q, outcome.scale))
}

/// `converge` takes a `usize` budget; clamp rather than wrap on 32-bit targets.
fn target_usize(target: u64) -> usize {
    target.min(usize::MAX as u64) as usize
}

fn search_cfg(policy: &Policy) -> SearchCfg {
    SearchCfg {
        q_lo: policy.q_floor,
        q_max: policy.q_max,
        s_lo: policy.s_floor,
        headroom_frac: 0.02,
        headroom_min: 2048,
    }
}

/// Warnings that are knowable from the cheap probe alone. Emitting them before
/// the work closure is what makes §7.5's "shown before the job starts" real,
/// and attaching them to every `FileReport` keeps them visible even when the
/// output path is later rejected.
fn probe_warnings(probe: &Probe) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if probe.signed {
        warnings.push(Warning::SignatureInvalidated);
    }
    if probe.encrypted {
        warnings.push(Warning::Encrypted);
    }
    if probe.animated {
        warnings.push(Warning::AnimatedRefused);
    }
    if probe.kind == Kind::Unsupported {
        warnings.push(Warning::UnsupportedFormat);
    }
    warnings
}

fn base_report(input: &Path, opts: &JobOptions, class: Class, in_bytes: u64) -> FileReport {
    FileReport {
        input: input.to_string_lossy().into_owned(),
        output: None,
        status: Status::Failed,
        in_bytes,
        out_bytes: None,
        target_bytes: opts.target,
        reached: false,
        min_achievable_bytes: None,
        policy: class,
        params: Params::default(),
        warnings: Vec::new(),
    }
}

fn apply_error(report: &mut FileReport, error: JobError) {
    match error {
        JobError::Infeasible { min_achievable } => {
            report.status = Status::Unreachable;
            report.min_achievable_bytes = Some(min_achievable as u64);
        }
        JobError::Other => report.status = Status::Failed,
        JobError::Cancelled => report.status = Status::Skipped,
    }
}

fn process_file(
    input: &Path,
    index: usize,
    opts: &JobOptions,
    allocator: &mut NameAllocator,
    cancel: &CancelToken,
    on: &mut dyn FnMut(Progress),
) -> FileReport {
    on(Progress::Stage {
        index,
        stage: StageName::Analysing,
    });

    let bytes = match std::fs::read(input) {
        Ok(bytes) => bytes,
        Err(_) => return base_report(input, opts, Class::Document, 0),
    };
    let in_bytes = bytes.len() as u64;
    let probe = match probe_bytes(&bytes) {
        Ok(probe) => probe,
        Err(_) => return base_report(input, opts, Class::Document, in_bytes),
    };

    // Surface every probe-derived warning before any work starts, not deep
    // inside a format-specific branch (spec §7.5). The report keeps a copy so
    // consumers that never watch Progress still see it.
    let early_warnings = probe_warnings(&probe);
    if !early_warnings.is_empty() {
        on(Progress::Warning {
            index,
            warnings: early_warnings.clone(),
        });
    }
    if probe.animated {
        // Spec §10: animated WebP/GIF is detected and refused *explicitly* in
        // the MVP. Silently emitting the first frame loses data.
        let mut report = base_report(input, opts, Class::Document, in_bytes);
        report.warnings = early_warnings;
        return report;
    }

    // PDF pixels are not decoded until Tasks 15–20; image kinds need them for
    // graphic/photo classification.
    let decoded = match probe.kind {
        Kind::Pdf | Kind::Unsupported => None,
        _ => match decode(&bytes) {
            Ok(decoded) => Some(decoded),
            Err(_) => return base_report(input, opts, Class::Document, in_bytes),
        },
    };
    let rgb = decoded.as_ref().map(flatten_on_white);
    let class = match opts.policy {
        PolicyChoice::Auto => classify(&probe, rgb.as_ref()),
        PolicyChoice::Document => Class::Document,
        PolicyChoice::Photo => Class::Photo,
    };
    let mut report = base_report(input, opts, class, in_bytes);
    report.warnings = early_warnings;

    let result = (|| -> Result<(), JobError> {
        let policy = if opts.allow_lower {
            policy_lower(class)
        } else {
            policy_for(class)
        };
        let cfg = search_cfg(&policy);
        let out = allocator.claim(input, opts.out_dir.as_deref());
        if out == input {
            return Err(anyhow::anyhow!("refusing to overwrite the input file").into());
        }
        let parent = out.parent().unwrap_or_else(|| Path::new(""));
        if !is_writable_dir(parent) {
            return Err(
                anyhow::anyhow!("output directory is not writable: {}", parent.display()).into(),
            );
        }

        let (encoded, params) = match probe.kind {
            Kind::Jpeg | Kind::WebP => {
                let mut encoder = CancellingProbe::new(
                    ImageProbe::new(&bytes)?.with_subsampling(policy.subsampling),
                    cancel,
                );
                let (encoded, q, scale) = compress(&mut encoder, opts.target, &cfg, index, on)?;
                (
                    encoded,
                    Params {
                        quality: Some(q),
                        scale: Some(scale),
                        ..Params::default()
                    },
                )
            }
            Kind::Png => {
                let pixels = decoded
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("PNG pixels are unavailable"))?;
                // Controller ruling 26: PNG's lowest representable rung is the
                // class floor, so `allow_lower` may lower quality (q_lo 25,
                // palettes down to 16 colours) but never resolution. Feeding
                // policy_lower's 0.15 to converge would probe a scale with no
                // rung at all and fail every lower-tier PNG at step 0.
                let scale_floor = policy_for(class).s_floor;
                let png_cfg = SearchCfg {
                    s_lo: scale_floor,
                    ..cfg
                };
                let mut encoder =
                    CancellingProbe::new(PngProbe::new(pixels, class, scale_floor), cancel);
                let (encoded, q, scale) = compress(&mut encoder, opts.target, &png_cfg, index, on)?;
                (
                    encoded,
                    Params {
                        quality: Some(q),
                        scale: Some(scale),
                        ..Params::default()
                    },
                )
            }
            Kind::Pdf => {
                // Signature/encryption warnings were emitted from the probe
                // before this closure ran (spec §7.5) and are already on the
                // report; a later path failure must not erase them.
                on(Progress::Stage {
                    index,
                    stage: StageName::Searching,
                });
                let outcome = match compress_pdf(&bytes, opts.target, &policy, cancel) {
                    Ok(outcome) => outcome,
                    Err(SearchError::Infeasible { min_achievable }) => {
                        return Err(JobError::Infeasible { min_achievable });
                    }
                    Err(SearchError::Probe(e)) => return Err(e.into()),
                };
                on(Progress::Stage {
                    index,
                    stage: StageName::Encoding,
                });
                (outcome.bytes, outcome.params)
            }
            Kind::Unsupported => {
                return Err(anyhow::anyhow!("unsupported input format").into());
            }
        };

        // Last chance before any bytes hit disk: a Cancel pressed while the
        // final encode stage was being reported must still write no output.
        if cancel.is_cancelled() {
            return Err(JobError::Cancelled);
        }
        write_atomic(&out, &encoded)?;
        on(Progress::Stage {
            index,
            stage: StageName::Verifying,
        });
        let written = std::fs::metadata(&out).map_err(anyhow::Error::from)?.len();
        if written != encoded.len() as u64 {
            return Err(anyhow::anyhow!(
                "written size {} != encoded size {}",
                written,
                encoded.len()
            )
            .into());
        }

        report.output = Some(out.to_string_lossy().into_owned());
        report.status = Status::Ok;
        report.out_bytes = Some(written);
        report.reached = written <= opts.target;
        report.params = params;
        Ok(())
    })();

    if let Err(error) = result {
        apply_error(&mut report, error);
    }
    report
}

/// Run all inputs in order. Parallelism across files arrives when the PDF tier
/// lands; a `rayon` pool here would complicate cancellation for no M0 benefit.
pub fn run(
    inputs: &[PathBuf],
    opts: &JobOptions,
    cancel: &CancelToken,
    on: &mut dyn FnMut(Progress),
) -> JobReport {
    let started = Instant::now();
    let started_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string());
    let mut allocator = NameAllocator::new();
    let total = inputs.len();
    let mut files = Vec::with_capacity(total);

    for (index, input) in inputs.iter().enumerate() {
        on(Progress::FileStarted {
            index,
            total,
            path: input.clone(),
        });
        // Checked between files only: once cancellation is observed, the file
        // is reported as skipped. No FileFinished event is emitted for it —
        // there is no finished work to report.
        if cancel.is_cancelled() {
            let in_bytes = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);
            let mut report = base_report(input, opts, Class::Document, in_bytes);
            report.status = Status::Skipped;
            files.push(report);
            continue;
        }
        let report = process_file(input, index, opts, &mut allocator, cancel, on);
        on(Progress::FileFinished {
            index,
            report: report.clone(),
        });
        files.push(report);
    }

    let job = JobReport {
        schema: SCHEMA,
        started_at,
        duration_ms: started.elapsed().as_millis() as u64,
        files,
    };
    on(Progress::Finished(job.clone()));
    job
}

/// Explicit merge mode: every input becomes one page of a single target-size
/// PDF. `JobOptions` and `run()` stay untouched (controller ruling 5); this is
/// a separate entry point because merge has a different output contract.
pub fn run_merge(
    inputs: &[PathBuf],
    opts: &JobOptions,
    cancel: &CancelToken,
    on: &mut dyn FnMut(Progress),
) -> JobReport {
    let started = Instant::now();
    let started_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string());

    // One output for the whole batch: name it after the first input but give it
    // a .pdf extension, then let the batch allocator keep the name collision-free.
    let base = inputs
        .first()
        .map(|path| path.with_extension("pdf"))
        .unwrap_or_else(|| PathBuf::from("merged.pdf"));
    let mut allocator = NameAllocator::new();
    let out = allocator.claim(&base, opts.out_dir.as_deref());

    // `allow_lower` is intentionally ignored: merge's single lower-tier retry
    // is internal to `merge_images_to_pdf_outcome` and always available.
    let class = match opts.policy {
        PolicyChoice::Auto | PolicyChoice::Document => Class::Document,
        PolicyChoice::Photo => Class::Photo,
    };
    let mut report = FileReport {
        input: inputs
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(", "),
        output: None,
        status: Status::Failed,
        in_bytes: inputs
            .iter()
            .map(|path| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0))
            .sum(),
        out_bytes: None,
        target_bytes: opts.target,
        reached: false,
        min_achievable_bytes: None,
        policy: class,
        params: Params::default(),
        warnings: Vec::new(),
    };

    on(Progress::FileStarted {
        index: 0,
        total: 1,
        path: out.clone(),
    });

    if cancel.is_cancelled() {
        report.status = Status::Skipped;
    } else {
        let result = (|| -> Result<(), JobError> {
            on(Progress::Stage {
                index: 0,
                stage: StageName::Analysing,
            });
            let bytes = inputs
                .iter()
                .map(std::fs::read)
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(anyhow::Error::from)?;
            if inputs.iter().any(|path| path.as_path() == out.as_path()) {
                return Err(anyhow::anyhow!("refusing to overwrite the input file").into());
            }
            let parent = out.parent().unwrap_or_else(|| Path::new(""));
            if !is_writable_dir(parent) {
                return Err(anyhow::anyhow!(
                    "output directory is not writable: {}",
                    parent.display()
                )
                .into());
            }

            on(Progress::Stage {
                index: 0,
                stage: StageName::Searching,
            });
            let outcome = match merge_images_to_pdf_outcome(&bytes, opts.target, class) {
                Ok(outcome) => outcome,
                Err(SearchError::Infeasible { min_achievable }) => {
                    return Err(JobError::Infeasible { min_achievable });
                }
                Err(SearchError::Probe(_)) => return Err(JobError::Other),
            };
            on(Progress::Stage {
                index: 0,
                stage: StageName::Encoding,
            });
            report.params = outcome.params.first().cloned().unwrap_or_default();

            write_atomic(&out, &outcome.bytes)?;
            on(Progress::Stage {
                index: 0,
                stage: StageName::Verifying,
            });
            let written = std::fs::metadata(&out).map_err(anyhow::Error::from)?.len();
            if written != outcome.bytes.len() as u64 {
                return Err(anyhow::anyhow!(
                    "written size {} != encoded size {}",
                    written,
                    outcome.bytes.len()
                )
                .into());
            }

            report.output = Some(out.to_string_lossy().into_owned());
            report.status = Status::Ok;
            report.out_bytes = Some(written);
            report.reached = written <= opts.target;
            Ok(())
        })();
        if let Err(error) = result {
            apply_error(&mut report, error);
        }
    }

    on(Progress::FileFinished {
        index: 0,
        report: report.clone(),
    });
    let job = JobReport {
        schema: SCHEMA,
        started_at,
        duration_ms: started.elapsed().as_millis() as u64,
        files: vec![report],
    };
    on(Progress::Finished(job.clone()));
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::sniff;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn compresses_a_jpeg_under_target_and_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.jpg");
        std::fs::copy(fixture("photo.jpg"), &src).unwrap();
        let mut events = Vec::new();
        let rep = run(
            std::slice::from_ref(&src),
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |e| events.push(e),
        );
        let f = &rep.files[0];
        assert_eq!(f.status, Status::Ok);
        assert!(f.out_bytes.unwrap() <= 40_000);
        assert!(f.reached);
        assert!(dir.path().join("photo-compressed.jpg").exists());
        assert!(matches!(events.last(), Some(Progress::Finished(_))));
    }

    #[test]
    fn one_bad_file_does_not_fail_the_batch() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("photo.jpg");
        std::fs::copy(fixture("photo.jpg"), &good).unwrap();
        let bad = dir.path().join("broken.pdf");
        std::fs::write(&bad, b"%PDF-1.7 garbage").unwrap();
        let rep = run(
            &[bad, good],
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        assert_eq!(rep.files[0].status, Status::Failed);
        // PDF is now a supported format: an unparseable PDF is a hard failure,
        // not an "unsupported format" warning. The vocabulary has no "corrupt
        // PDF" variant, matching the corpus's corrupt.png case.
        assert!(rep.files[0].warnings.is_empty());
        assert_eq!(rep.files[1].status, Status::Ok);
    }

    #[test]
    fn cancellation_stops_before_the_next_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.jpg");
        std::fs::copy(fixture("photo.jpg"), &a).unwrap();
        std::fs::copy(fixture("photo.jpg"), &b).unwrap();
        let tok = CancelToken::new();
        let mut n = 0;
        let rep = run(
            &[a, b],
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &tok,
            &mut |e| {
                if let Progress::FileFinished { .. } = e {
                    n += 1;
                    tok.cancel();
                }
            },
        );
        assert_eq!(n, 1);
        assert_eq!(rep.files[1].status, Status::Skipped);
    }

    struct CancelOnFirstProbe {
        cancel: CancelToken,
        calls: usize,
    }
    impl SizeProbe for CancelOnFirstProbe {
        fn size(&mut self, _q: u8, _scale: f32) -> anyhow::Result<usize> {
            self.calls += 1;
            if self.calls == 1 {
                self.cancel.cancel();
            }
            Ok(1000)
        }
    }
    // `compress` needs the accepted point's bytes; this probe cancels during
    // `converge`, so the bytes are never requested.
    impl EncoderProbe for CancelOnFirstProbe {
        fn take_encoded(&mut self) -> Option<Vec<u8>> {
            None
        }
    }

    #[test]
    fn cancellation_stops_before_the_next_encode() {
        let cancel = CancelToken::new();
        let mut probe = CancellingProbe::new(
            CancelOnFirstProbe {
                cancel: cancel.clone(),
                calls: 0,
            },
            &cancel,
        );
        let cfg = SearchCfg {
            q_lo: 60,
            q_max: 88,
            s_lo: 0.30,
            headroom_frac: 0.02,
            headroom_min: 2048,
        };
        let result = compress(&mut probe, 1_000_000, &cfg, 0, &mut |_| {});
        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
    }

    #[test]
    fn cancelled_file_writes_no_output_and_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.jpg");
        std::fs::copy(fixture("photo.jpg"), &src).unwrap();
        let tok = CancelToken::new();
        let worker_tok = tok.clone();
        let mut events = Vec::new();
        let rep = run(
            &[src],
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &tok,
            &mut |e| {
                if matches!(
                    e,
                    Progress::Stage {
                        stage: StageName::Searching,
                        ..
                    }
                ) {
                    worker_tok.cancel();
                }
                events.push(e);
            },
        );
        assert_eq!(rep.files[0].status, Status::Skipped);
        assert!(rep.files[0].output.is_none());
        assert!(!dir.path().join("photo-compressed.jpg").exists());
        assert!(matches!(events.last(), Some(Progress::Finished(_))));

        // A PDF cancelled at a tier boundary takes the same Skipped path:
        // compress_pdf carries the Cancelled sentinel, not a plain error.
        let pdf = dir.path().join("scanned.pdf");
        std::fs::copy(fixture("scanned.pdf"), &pdf).unwrap();
        let pdf_tok = CancelToken::new();
        let worker = pdf_tok.clone();
        let mut pdf_events = Vec::new();
        let rep = run(
            &[pdf],
            &JobOptions {
                target: 500_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &pdf_tok,
            &mut |e| {
                if matches!(
                    e,
                    Progress::Stage {
                        stage: StageName::Searching,
                        ..
                    }
                ) {
                    worker.cancel();
                }
                pdf_events.push(e);
            },
        );
        assert_eq!(rep.files[0].status, Status::Skipped, "{:?}", rep.files[0]);
        assert!(rep.files[0].output.is_none());
        assert!(!dir.path().join("scanned-compressed.pdf").exists());
        assert!(matches!(pdf_events.last(), Some(Progress::Finished(_))));
    }

    #[test]
    fn png_input_stays_png_and_never_drops_below_the_floor() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("screenshot.png");
        std::fs::copy(fixture("screenshot.png"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        let f = &rep.files[0];
        assert_eq!(f.status, Status::Ok);
        assert!(f.out_bytes.unwrap() <= 40_000);
        let out = dir.path().join("screenshot-compressed.png");
        assert_eq!(sniff(&std::fs::read(&out).unwrap()), Kind::Png);
        assert!(f.params.scale.unwrap() >= 0.50 - 1e-6);
    }

    /// Regression for fix round 1: `allow_lower` lowers PNG quality (q_lo 25,
    /// 16-colour palette rungs) but must not lower the resolution below the
    /// class floor — the old adapter was handed s_lo=0.15, had no such rung,
    /// and failed every lower-tier PNG at converge step 0.
    #[test]
    fn png_with_allow_lower_keeps_the_class_scale_floor() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("screenshot.png");
        std::fs::copy(fixture("screenshot.png"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 20_000,
                policy: PolicyChoice::Auto,
                allow_lower: true,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        let f = &rep.files[0];
        assert_eq!(f.status, Status::Ok, "unexpected result: {f:?}");
        assert!(f.reached);
        assert!(f.out_bytes.unwrap() <= 20_000);
        let out = dir.path().join("screenshot-compressed.png");
        assert_eq!(sniff(&std::fs::read(&out).unwrap()), Kind::Png);
        assert!(f.params.scale.unwrap() >= 0.50 - 1e-6);
    }

    #[test]
    fn png_adapter_never_selects_a_scale_below_the_policy_floor() {
        for (class, floor, image) in [
            (Class::Document, 0.50, "screenshot.png"),
            (Class::Photo, 0.30, "tiny.png"),
        ] {
            let decoded = decode(&std::fs::read(fixture(image)).unwrap()).unwrap();
            let mut adapter = PngProbe::new(&decoded, class, floor);
            for scale in [0.1, 0.3, 0.4, 0.5, 0.55, 0.7, 0.85, 1.0] {
                for q in [25, 50, 60, 70, 80, 90, 100] {
                    adapter.size(q, scale).unwrap();
                    assert!(
                        adapter.selected_scale() >= floor - 1e-6,
                        "{class:?} at (q={q}, scale={scale}) selected {}",
                        adapter.selected_scale()
                    );
                    assert!(adapter.selected_scale() <= scale.max(floor) + 1e-6);
                }
            }
        }
    }

    #[test]
    fn take_encoded_returns_bytes_for_the_accepted_probe() {
        let jpeg = std::fs::read(fixture("photo.jpg")).unwrap();
        let mut encoder = ImageProbe::new(&jpeg).unwrap();
        let outcome =
            converge(&mut encoder, 40_000, &search_cfg(&policy_for(Class::Photo))).unwrap();
        assert_eq!(
            encoder.size(outcome.q, outcome.scale).unwrap(),
            outcome.bytes
        );
        assert_eq!(encoder.take_encoded().unwrap().len(), outcome.bytes);

        let png = std::fs::read(fixture("screenshot.png")).unwrap();
        let decoded = decode(&png).unwrap();
        let mut encoder = PngProbe::new(&decoded, Class::Document, 0.50);
        let outcome = converge(
            &mut encoder,
            40_000,
            &search_cfg(&policy_for(Class::Document)),
        )
        .unwrap();
        assert_eq!(
            encoder.size(outcome.q, outcome.scale).unwrap(),
            outcome.bytes
        );
        assert_eq!(encoder.take_encoded().unwrap().len(), outcome.bytes);
    }

    #[test]
    fn unreachable_target_reports_min_achievable_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.jpg");
        std::fs::copy(fixture("photo.jpg"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 1,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        assert_eq!(rep.files[0].status, Status::Unreachable);
        assert!(rep.files[0].min_achievable_bytes.unwrap() > 1);
        assert!(rep.files[0].output.is_none());
    }

    #[test]
    fn pdf_input_is_compressed_and_reported_as_a_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("scanned.pdf");
        std::fs::copy(fixture("scanned.pdf"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 500_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Ok, "unexpected report: {file:?}");
        assert!(file.reached);
        assert!(file.out_bytes.unwrap() <= 500_000);
        assert_eq!(file.params.tier, Some(1));
        let out = dir.path().join("scanned-compressed.pdf");
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(sniff(&bytes), Kind::Pdf);
        assert_eq!(
            lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),
            12
        );
    }

    #[test]
    fn signed_pdf_surfaces_the_signature_warning() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("signed.pdf");
        std::fs::copy(fixture("signed.pdf"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 10_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Ok, "unexpected report: {file:?}");
        assert!(
            file.warnings.contains(&Warning::SignatureInvalidated),
            "signed PDF must warn: {file:?}"
        );
    }

    /// Final review: §10 requires animated WebP to be *refused explicitly*,
    /// not silently downgraded to its first frame.
    #[test]
    fn animated_webp_is_refused_with_an_explicit_warning_and_no_output() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("anim.webp");
        std::fs::copy(fixture("anim.webp"), &src).unwrap();
        let mut events = Vec::new();
        let rep = run(
            &[src],
            &JobOptions {
                target: 40_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |e| events.push(e),
        );
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Failed, "unexpected report: {file:?}");
        assert!(file.output.is_none());
        assert_eq!(file.warnings, vec![Warning::AnimatedRefused]);
        assert!(!dir.path().join("anim-compressed.webp").exists());
        assert!(
            events.iter().any(
                |e| matches!(e, Progress::Warning { warnings, .. } if warnings.contains(&Warning::AnimatedRefused))
            ),
            "no early animated warning event: {events:?}"
        );
        assert!(
            !events.iter().any(|e| matches!(
                e,
                Progress::Stage {
                    stage: StageName::Encoding,
                    ..
                }
            )),
            "an animated file must never be encoded"
        );
    }

    /// Final review: the warning must be announced from the probe before any
    /// encoding, not only after the PDF branch's path checks pass.
    #[test]
    fn signed_pdf_warning_is_emitted_before_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("signed.pdf");
        std::fs::copy(fixture("signed.pdf"), &src).unwrap();
        let mut events = Vec::new();
        let rep = run(
            &[src],
            &JobOptions {
                target: 10_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |e| events.push(e),
        );
        assert_eq!(rep.files[0].status, Status::Ok);
        let warning_at = events
            .iter()
            .position(|e| {
                matches!(e, Progress::Warning { warnings, .. } if warnings.contains(&Warning::SignatureInvalidated))
            })
            .expect("no early signature warning event");
        let encoding_at = events
            .iter()
            .position(|e| {
                matches!(
                    e,
                    Progress::Stage {
                        stage: StageName::Encoding,
                        ..
                    }
                )
            })
            .expect("no encoding stage");
        assert!(
            warning_at < encoding_at,
            "warning must precede encoding: {events:?}"
        );
    }

    /// Final review: a signed PDF whose output path fails still carries the
    /// §7.5 warning on its `FileReport`.
    #[test]
    fn signed_pdf_warning_survives_a_later_path_failure() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("signed.pdf");
        std::fs::copy(fixture("signed.pdf"), &src).unwrap();
        // A regular file used as `out_dir` cannot host the output; the work
        // closure fails at its writability pre-flight, after the probe.
        let blocker = dir.path().join("not-a-directory");
        std::fs::write(&blocker, b"x").unwrap();
        let mut events = Vec::new();
        let rep = run(
            &[src],
            &JobOptions {
                target: 10_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: Some(blocker),
            },
            &CancelToken::new(),
            &mut |e| events.push(e),
        );
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Failed, "unexpected report: {file:?}");
        assert!(file.output.is_none());
        assert!(
            file.warnings.contains(&Warning::SignatureInvalidated),
            "the warning must survive the path failure: {file:?}"
        );
        assert!(events.iter().any(
            |e| matches!(e, Progress::Warning { warnings, .. } if warnings.contains(&Warning::SignatureInvalidated))
        ));
    }

    #[test]
    fn merge_run_writes_one_pdf_for_all_inputs_and_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.png");
        std::fs::copy(fixture("photo.jpg"), &a).unwrap();
        std::fs::copy(fixture("tiny.png"), &b).unwrap();
        let mut events = Vec::new();
        let rep = run_merge(
            &[a, b],
            &JobOptions {
                target: 200_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |event| events.push(event),
        );
        assert_eq!(rep.files.len(), 1);
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Ok, "unexpected report: {file:?}");
        assert!(file.reached);
        let out = dir.path().join("a-compressed.pdf");
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(sniff(&bytes), Kind::Pdf);
        assert_eq!(
            lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),
            2
        );
        assert!(matches!(events.last(), Some(Progress::Finished(_))));
    }

    #[test]
    fn encrypted_pdf_fails_clearly_and_surfaces_the_warning() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("encrypted.pdf");
        std::fs::copy(fixture("encrypted.pdf"), &src).unwrap();
        let rep = run(
            &[src],
            &JobOptions {
                target: 10_000,
                policy: PolicyChoice::Auto,
                allow_lower: false,
                out_dir: None,
            },
            &CancelToken::new(),
            &mut |_| {},
        );
        let file = &rep.files[0];
        assert_eq!(file.status, Status::Failed);
        assert!(file.output.is_none());
        assert!(
            file.warnings.contains(&Warning::Encrypted),
            "encrypted PDF must warn: {file:?}"
        );
    }
}
