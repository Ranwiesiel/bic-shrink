# M1 — GUI Progress Surface — Design Specification

**Status:** Draft for review
**Date:** 2026-11-25
**Owners:** Windows track + core (Ronggo) · Linux track (collaborator)
**Branch:** `feat/m1-gui` (off `feat/m0-engine` at `5a02255`)

**Authority.** This document is subordinate to
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (the binding
spec). It refines §3.1, §7.4, §7.5, §9.1, §10 and §12 for M1 only. Where it is
silent, the binding spec governs. It changes no frozen wire contract:
`bic_ipc::Request`, `JobReport`, `SCHEMA`, exit codes and output naming stay as
they are.

---

## 1. What M1 is

A `bic-gui` binary that starts, shows a progress surface inside the cold-start
budget, consumes the existing `Progress` stream from `bic-core`, and is usable
with no shell integration at all. Its exit criterion is the binding spec's M1
row: **first frame ≤ 150 ms p50; usable without any shell integration**.

**In scope:** fast-starting progress skeleton; Custom-size mode; in-window
drag-and-drop on Windows; cooperative cancellation; `BIC_TRACE` checkpoints;
a 50-launch p50/p95 cold-start bench; the small `bic-core` changes cancellation
requires; the `xtask` and `CODEOWNERS` files the binding spec already lists.

**Not in M1:** any shell integration (M3a/M3b/Nautilus), video/audio, format
conversion, macOS, Linux GTK4, the resident-agent fallback, a hard CI
performance gate.

## 2. Recorded rulings

These settle questions the binding spec left open. They are inputs to the plan,
not things to re-decide during implementation.

| # | Ruling | Consequence |
|---|---|---|
| R1 | **O1 = shared Slint** on both platforms; native GTK4 not forked. | One Slint UI codebase. Linux track may tweak it later; no GTK4 crate in M1. |
| R2 | **Cancellation is cooperative and mid-file.** | `bic-core` gains cancel checks at encode and per-image boundaries. Joint-owner review; wasm purity gate must remain green. |
| R3 | **Drag-and-drop means onto the running window.** | Windows native drop hook feeds paths into the same job-start path as argv. Linux equivalent belongs to the Linux track. |
| R4 | **Bench lives in `xtask` and is measured-only.** | `cargo xtask bench-cold-start` prints p50/p95 and records results; no CI assertion on hardware-dependent numbers. |
| R5 | **Verify on Windows GNU host; keep UI source platform-neutral.** | Build/test/bench here with the mandated env vars. Only the drop hook is `cfg(windows)`. Linux build is M2. |
| R6 | **Artifact chain = this narrow spec, then a separate M1 plan.** | No amendment to the binding spec. |
| R7 | **Pre-existing corpus defect fixed first.** | `corpus/corrupt.png` byte 8 was `0D` instead of PNG's `0A`; the binary fixture is repaired, `.gitattributes` marks image fixtures binary, and the M1 branch baseline is green (125 tests, wasm exit 0). |

## 3. Architecture

**Boundary choice:** `bic-gui` links `bic-core` in-process. After the first
frame it spawns a worker thread that calls `exec::run` / `exec::run_merge`;
`Progress` crosses a `std::sync::mpsc` channel of capacity 256 and a Slint timer
drains it on the UI thread. `CancelToken` is already `Arc<AtomicBool>`, so the UI and worker share
one token without a new IPC contract. The alternative — a child `bic` process
with a new progress protocol — is rejected for M1: it would invent a second
contract, complicate cancellation, and risk partial temp files under a hard
kill. It remains the measured-failure fallback if R4's bench shows the budget
is unreachable; the binding spec's resident-agent fallback stays out of MVP.

Dependency direction is one-way: `bic-gui → { bic-core, bic-ipc }`. `bic-core`
never learns about Slint, argv, config files or window handles.

### Module split

| Module | One purpose |
|---|---|
| `main.rs` | argv/request dispatch, trace bootstrap, Slint event loop, exit-code mapping |
| `argv.rs` | Parse the three invocation forms and load `--request` JSON; check schema |
| `state.rs` | Pure `ViewState` plus `apply(&mut ViewState, Progress)`; no Slint types |
| `job.rs` | Worker thread: builds `JobOptions`, runs the job, forwards `Progress`, owns `CancelToken` |
| `config.rs` | Read/write `%APPDATA%\BuiltInCompress\config.toml` |
| `drop.rs` | `cfg(windows)` native in-window drop hook → `Vec<PathBuf>`; non-Windows stub |
| `trace.rs` | `BIC_TRACE=1` checkpoint clock and stderr lines |
| `ui.slint` | Skeleton window, Custom window, warning and result states |

`state.rs` is the test seam: it is a pure fold over `Progress`, so the GUI's
event semantics are testable without a display or a worker thread. Slint
bindings read `ViewState`; they never interpret events directly.

`xtask/` and `CODEOWNERS` are added at the repository root as the binding
spec's file tree requires. `xtask` is a workspace member; it depends on no
GUI or engine crate.

## 4. Invocation contract

The GUI binary is the single UI entry point (binding §3.2):

```
bic-gui --request <path-to-request.json>
bic-gui --preset 500k -- <path>...
bic-gui <path>...                       # Custom mode, default target
```

`--request` reads `bic_ipc::Request`, calls `Request::check_schema`, and rejects
an unknown major with exit code 2 **before a window is created** (this is also
the headless test seam). Preset and Custom paths build the equivalent `Request`
in memory; nothing downstream distinguishes them except which UI is shown.

Exit codes are the shared contract: `0` all reached, `1` partial, `2` usage,
`3` nothing produced (hard failure), `4` nothing produced (all unreachable).
The GUI derives them from the final `JobReport` statuses using the same mapping
as `bic-cli`, never from message strings.

`parse_target` moves from `bic-cli::main` into `bic_ipc` (additive, source-only;
the frozen types are unchanged) and is called by both binaries. It accepts the
binding §10 forms — `500 KB`, `1.5 MB`, `500k`, `1,5 MB` — with a 10,000-byte
floor. One implementation, one set of tests.

## 5. Progress consumption and UI states

| `Progress` variant | UI effect |
|---|---|
| `FileStarted { index, total, path }` | Set file name, "i of N", indeterminate bar; clear prior warning/result |
| `Warning { index, warnings }` | Show the §7.5 banner immediately as a label: signature invalidated, encrypted, animated refused, unsupported format |
| `Stage { index, stage }` | Update stage text (Analysing → Searching → Encoding → Verifying) |
| `FileFinished { index, report }` | Record per-file status; on `Unreachable` show the closest-achievable message with **Try harder…** and **Cancel** |
| `Finished(JobReport)` | Summary, **Show in folder**, auto-close after 1.2 s on full success |

`Progress::Warning` is emitted by `exec::process_file` from the cheap probe,
before decoding or encoding; the GUI must render it as soon as it arrives. It
is a label, not a modal: preset verbs are unattended, so no dialog may block
the job. The banner stays visible through `Finished` for that file. A test on
the pure fold asserts the warning is present before any `Stage::Encoding` is
applied, and a second asserts it survives a later path failure.

**Unreachable UX** follows binding §7.4: *"Can't reach 500 KB. Closest is 610 KB
at acceptable quality."* **Try harder…** opens Custom with the target prefilled
and the allow-lower-quality toggle available. **Cancel** cancels the token.

**Custom mode** shows a target field, policy selector (`auto`/`document`/
`photo`), the allow-lower toggle, **Compress** and **Cancel**. Its initial
target comes from config; a successful custom job writes `last_custom_target`
back. On success the window stays open with a result summary. Preset and
`--request` paths never open the Custom controls.

## 6. Startup path and instrumentation

Six `BIC_TRACE` checkpoints, with deltas measured from the first instruction
in `main`:

| Name | Point |
|---|---|
| `main` | T0 at entry |
| `args` | argv or request parsed and schema-checked |
| `ui` | Slint component constructed |
| `surface` | window shown and renderer ready |
| `frame_submit` | first frame submitted to the renderer |
| `frame_present` | first-frame callback ran — the measured endpoint |

With `BIC_TRACE=1`, `trace.rs` writes `BIC_TRACE <name> <micros>us` to stderr
for each checkpoint. Without it, no trace output and no measurable overhead.

Startup controls from binding §9.1: embed one font and disable system font
discovery; use the software renderer for the ~420×180 surface so first frame
does not wait on GPU surface init; instantiate only the skeleton tree first; spawn the worker from
a single-shot timer **after** `frame_present`, so no engine work delays the
first frame. The release profile's `panic = "unwind"` (ledger ruling 35) is
kept; its startup cost is measured rather than reverted speculatively.

## 7. Cold-start bench

`cargo xtask bench-cold-start [--launches 50] [--binary PATH]` launches fresh
`bic-gui` processes with `BIC_TRACE=1` and a fixed request, parses the
`frame_present` microsecond value from each, computes p50 and p95, prints a
table, and records results with hardware, OS and toolchain identifiers in
`docs/superpowers/2026-11-25-m1-cold-start-bench.md`.

"Cold" means a fresh process launch; page-cache state is recorded, not
flushed, because cache invalidation is not available without elevated
privileges on Windows. The ≤ 150 ms p50 target is a **measurement to act on**,
not a CI assertion. If it is missed, the plan's final task records the numbers
and the child-process fallback is evaluated in a later decision — it is not
silently adopted inside M1.

## 8. Cooperative cancellation

Two engine seams, both pure Rust so the wasm gate stays green:

1. In `exec.rs`, a `CancellingProbe` wrapper checks `CancelToken` before each
   `size()` call in the convergence loop. Cancellation returns an `anyhow`
   error carrying a private `Cancelled` sentinel; `compress` downcasts it into
   `JobError::Cancelled`. This avoids changing `search.rs`'s API.
2. `pdf::tier1` gains a `&CancelToken` parameter and checks it between image
   rewrites; `compress_pdf` already checks between tiers and DPI probes.

`JobError::Cancelled` maps to `Status::Skipped` with no output; `Progress::Finished`
still fires so the UI can settle. The UI sets the token on **Cancel** and shows
"Stopping…"; it only claims completion on `Finished`, because cancellation is
cooperative and the worker may be finishing an encode. Both `bic-core` edits
are jointly owned and go through `CODEOWNERS` review.

## 9. Drag-and-drop

A `cfg(windows)` module registers a drop target against the Slint window's
native handle and converts `HDROP` into `Vec<PathBuf>`. Dropping files onto a
running window therefore enters the same `start_job(paths)` function as
bare-argv Custom launches and preset paths; there is no second job path. The
non-Windows module compiles to a no-op that reports drop as unsupported, so
the UI source stays platform-neutral per R5. The concrete Slint accessor for
the native handle is pinned to the Slint version recorded by the plan during
scaffolding.

## 10. Configuration

`%APPDATA%\BuiltInCompress\config.toml` (binding §8.4): `[compress] policy`,
`last_custom_target`, `keep_original` (always true in MVP), and `[ui]`
`show_in_folder_after`. A missing or malformed file falls back to defaults
(`auto`, `1 MB`, `true`) without an error dialog. `config.rs` lives in the GUI;
`bic-core` never reads it.

## 11. Testing

- Pure `ViewState` tests: Warning before Encoding; Unreachable → Try harder;
  success → auto-close; skipped → no false success.
- `argv.rs` tests for all three invocation forms, schema rejection, and exit-2
  before window creation.
- Shared `parse_target` tests move with the function into `bic_ipc`.
- `trace.rs` ordering/monotonic-delta test using an injected clock.
- Bench statistics test on a fixed sample vector (p50/p95, odd and even counts).
- `config.rs` round-trip test in a temp directory.
- All 125 M0 tests and the wasm purity gate re-run after the `bic-core` edits.
- Manual acceptance: drop files onto the running window; cancel a single
  large PDF; run `BIC_TRACE=1` and the 50-launch bench.

## 12. Files and ownership

| Area | Files | Owner |
|---|---|---|
| GUI | `crates/bic-gui/**`, `crates/bic-gui/Cargo.toml` | Ronggo (MVP) |
| Core | `crates/bic-core/src/exec.rs`, `crates/bic-core/src/pdf/tier1.rs` | joint — both approve |
| Contract | `crates/bic-ipc/src/lib.rs`, `crates/bic-cli/src/main.rs` | joint / Ronggo |
| Tooling | `Cargo.toml`, `Cargo.lock`, `xtask/**`, `CODEOWNERS` | Ronggo |
| Fixtures | `corpus/corrupt.png`, `.gitattributes` (R7) | joint |
| Docs | this spec, M1 plan, bench results | both |

Any task adding a dependency commits the regenerated `Cargo.lock` in the same
task (standing M0 instruction).

## 13. Risks and deferred items

| Risk / deferral | Handling |
|---|---|
| Full codec set linked into the GUI pushes cold start over 150 ms | UI-side controls in §6; measure before considering the child-process fallback. `panic = "unwind"` cost is measured, not reverted blindly. |
| Slint native-handle API differs from assumption | Pinned during scaffolding via current Slint docs; drop hook stays isolated in `drop.rs`. |
| Joint-owner core edits slow the milestone | Keep both edits small and pure; run the wasm gate after each. |
| Linux in-window drop absent in M1 | Explicitly the Linux track's work under R1/R5. |
| Bench numbers vary by machine | Record hardware/OS/toolchain; no CI gate (R4). |

## 14. Acceptance criteria

1. All three invocation forms work; unknown schema major exits 2 before a
   window appears.
2. Skeleton first frame occurs before any engine work; `Progress::Warning` is
   visible before `Stage::Encoding`.
3. Custom mode parses every binding §10 size form, honours policy and
   allow-lower, and persists `last_custom_target`.
4. Dropping files onto the running window starts a job.
5. Cancel during a single large PDF stops before the next encode/page and
   leaves no output file.
6. `BIC_TRACE=1` emits all six named checkpoints; the bench reports p50/p95
   over 50 launches and records them.
7. 125 M0 tests green, wasm purity gate exit 0, `cargo fmt --all -- --check`
   clean on committed files.
