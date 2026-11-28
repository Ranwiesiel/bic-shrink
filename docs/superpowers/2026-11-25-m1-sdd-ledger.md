# SDD ledger — plan: docs/superpowers/plans/2026-11-25-m1-gui.md

Worktree: `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m1-gui`
Branch: `feat/m1-gui`
BASE for execution: `dc3406f`
Specs: `docs/superpowers/specs/2026-11-25-m1-gui-design.md` (M1 authority) and
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (binding authority).
Execution method: subagent-driven (chosen by the human partner).

## Environment notes

- Every cargo command must begin with `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.
- Baseline at `9e6b774`: 125 tests green, `cargo check -p bic-core --target wasm32-unknown-unknown` exit 0. Corpus fixture `corrupt.png` was repaired and `.gitattributes` updated before execution; those commits precede this ledger.
- Slint 1.19.1 pinned from crates.io; features `std`, `compat-1-2`, `backend-winit`, `renderer-software`, `raw-window-handle-06`, with default features off. `software-renderer-systemfonts` stays off. Verified from Slint's published Cargo.toml and Context7 docs.
- `Window::window_handle()` only returns a handle after an event-loop iteration following `show()` — drop hook installation belongs in the first-frame callback.
- `SetWindowSubclass`/`DefSubclassProc` (comctl32) is the interception mechanism; `DragAcceptFiles`/`DragQueryFileW`/`DragFinish` come from `windows-sys` 0.61.

## Controller rulings from design approval

1. **Ruling:** O1 resolved as shared Slint for both platforms; no GTK4 fork in M1. *Cost if wrong:* Linux track would need its own UI codebase.
2. **Ruling:** cancellation is cooperative and mid-file; `bic-core` gains encode/page checks and the wasm gate stays green. *Cost if wrong:* a single-file Cancel button does nothing, contradicting spec §10.
3. **Ruling:** drag-and-drop means onto the running window on Windows; Linux equivalent deferred. *Cost if wrong:* only drop-onto-exe (argv) would work.
4. **Ruling:** bench lives in `xtask` and is measured-only; no hardware-dependent CI gate. *Cost if wrong:* flaky CI failures on machines other than the reference.
5. **Ruling:** verify on the Windows GNU host; keep UI source platform-neutral with the drop hook behind `cfg(windows)`. *Cost if wrong:* shared-GUI decision silently becomes Windows-only.
6. **Ruling:** narrow M1 spec written before the plan, both reviewed and approved. *Cost if wrong:* plan would argue from an unapproved design.
7. **Ruling (baseline):** `corpus/corrupt.png` byte 8 repaired to `0A` and image fixtures marked binary in `.gitattributes`. *Cost if wrong:* pre-existing corpus failure makes later test results ambiguous.

## Pre-flight conflict scan

Cross-task rows (shared file or interface):

| Pair | What one produces / the other consumes | Finding |
|---|---|---|
| T1↔T6,T8 | `bic_ipc::parse_target` / argv target input and Custom target text | Clean. Signature fixed in T1. |
| T2↔T7 | `Cancelled` sentinel and `Status::Skipped` / job exit-code mapping | Clean. T7 maps report status, not error text. |
| T2↔T4,T7,T9 | wasm purity gate re-run | Clean; core edits are pure Rust. |
| T3↔T10 | `percentile_nearest_rank`, `parse_frame_micros`, `bench_with` / bench launcher | Fixed: T10 now uses injected stderr provider, no script fixture. |
| T4↔T5,T7,T8,T9 | `AppWindow` properties/callbacks and `Trace` / UI bindings | Clean; exact names pinned in T4 Interfaces. |
| T4↔T9 | `raw-window-handle-06` feature / native-handle drop hook | Clean; feature enabled in T4, consumed in T9. |
| T5↔T7,T8 | `ViewState` / `apply` and `try_harder_launch` | Fixed: `target_bytes` and `allow_lower` defined in T5, not added in T8. |
| T6↔T7,T8 | `Launch::Custom { paths, target, allow_lower }` / `job_options` and Try harder | Fixed: final shape defined in T6; T7/T8 tests match. |
| T6↔T8 | `Config` / `save` on successful Custom | Clean. |
| T7↔T8,T9 | `job::start` / restart and drop-path launch | Clean; T9 uses a separate drop channel. |
| T7↔T4 | worker start after `frame_present` | Clean; T7 spawns inside first-frame callback. |
| T3,T4,T9↔T10 | `Cargo.toml`/`Cargo.lock` edits | Clean; each dep-adding task commits the lockfile. |

Self-consistency rows (one per task):

| Task | Check |
|---|---|
| T1 | Test move keeps workspace total at 125; CLI drops to 4, IPC rises to 5. Clean. |
| T2 | `tier1` signature change cascades to `pdf/mod.rs` and in-file tests; sentinel downcast path stated. Clean. |
| T3 | xtask std-only; alias added in `.cargo/config.toml`; CODEOWNERS handles deferred. Clean. |
| T4 | Font import, build script, renderer selection and six checkpoints all named. Clean. |
| T5 | `apply` consumes `Progress`; all four required mapping tests named. Clean. |
| T6 | Three argv forms plus config roundtrip; exit-2-before-window is testable headlessly. Clean. |
| T7 | Exit-code test and two `job_options` tests; worker start location pinned. Clean. |
| T8 | Uses fields defined in T5/T6; callbacks and 1.2 s timer named. Clean. |
| T9 | UTF-16 decode test and non-Windows stub test; subclass lifetime pinned. Clean. |
| T10 | Injected stderr makes the bench test deterministic; results file path pinned. Clean. |

## Rulings made before execution

1. **Ruling:** corrected plan test counts after T1: bic-gui counts are 2 (T4), 6 (T5), 10 (T6), 13 (T7), 15 (T8), 17 (T9); xtask 3 at T10; workspace 143 at T7 and 148 at completion. *Cost if wrong:* implementers chase phantom missing tests.
2. **Ruling:** T10's bench unit test uses an injected stderr provider (`bench_with`) instead of a platform shell fixture. *Cost if wrong:* a Windows-only `.cmd` fixture makes the test untestable or flaky.
3. **Ruling:** T4's font is a single OFL-licensed static font (`NotoSans-Regular.ttf`) committed with `OFL.txt`; download it from the upstream Google Fonts repository. If network access fails, copy any locally available OFL font with its licence and record the substitution in the report. *Cost if wrong:* no embedded font, so the software renderer has no glyphs and first frame fails.
4. **Ruling:** subagent `model` is omitted because the tool contract forbids setting it unless the human asks for a specific model; agents inherit the session model. *Cost if wrong:* none for correctness; cost/quality tuning is unavailable.

## Dispatch log

- Task 1: dispatched, BASE `dc3406f`, agent `ses_def0c549affeix3WER5fbemYE1`.
- Task 1: implementer DONE, commit `f1110a6`; 5/5 bic-ipc + 4/4 bic-cli tests, RED/GREEN evidenced, fmt and wasm clean.
- Task 1: task reviewer dispatched, agent `ses_def061f2affer15FDPN3RX4kQs`, diff `dc3406f..f1110a6`.
- Task 1: review spec ✅, quality Approved. ⚠️ verification claims resolved by reading `task-1-report.md` (RED/GREEN output, fmt exit 0, wasm exit 0 all evidenced).
- Task 1: minor (deferred): `crates/bic-ipc/src/lib.rs:3,55` imports `Result` from anyhow, shadowing the prelude alias; harmless today, recommend `anyhow::Result<u64>` fully qualified in a future cleanup.
- Task 1: complete (commits `dc3406f..f1110a6`, review clean).
- Task 2: dispatched, BASE `f1110a6`, agent `ses_def046a01ffeVKtelJh5CM6Fwc`.
- Task 2: implementer DONE_WITH_CONCERNS, commit `2f7ff5b`; 118 core / 128 workspace, wasm and fmt clean. Concerns 2 (merge) and 4 (post-write timing) deferred as out-of-scope/inherent.
- Task 2: Ruling: every cancellation checkpoint reachable from `exec::run` must carry the `Cancelled` sentinel so the GUI reports Skipped, not Failed — cost if wrong: user cancel shown as a failure. Concern 1 (plain-string errors in `compress_pdf`) and concern 3 (inline-image loop) are therefore in scope; resumed the same implementer before review, no new test count.
- Task 2: follow-up DONE, commit `1805482`; 118 core / 128 workspace, wasm and fmt clean.
- Task 2: task reviewer dispatched, agent `ses_deed9695cffesDlZvCuJ5gbNkz`, diff `f1110a6..1805482`.
- Task 2: review spec ✅, quality Approved. ⚠️ test-evidence item resolved by reading `task-2-report.md` (EXIT=0 recorded for 118 core / 128 workspace, wasm, fmt).
- Task 2: minor (deferred): `crates/bic-core/src/exec.rs:913-940` PDF cancel test reaches only the "before tier 1" checkpoint, not the DPI-search checkpoint or the `.context(...)`-wrapped tier1 sentinel; those were verified only by removed temporary tests.
- Task 2: minor (deferred): `crates/bic-core/src/pdf/tier1.rs:2152-2165` test sets the token before `tier1`, so it proves "before first image" not "between images"; inline-image loop has no dedicated test.
- Task 2: complete (commits `f1110a6..1805482`, review clean, 2 deferred minors).
- Task 3: dispatched, BASE `1805482`, agent `ses_deed587acffe8qfWO62cwu0KEr`.
- Task 3: implementer DONE_WITH_CONCERNS, commit `ba2d015`; 130 workspace tests (2 new), fmt and wasm clean. Concerns are observations: dependency-free `xtask` package entry added to `Cargo.lock` (correct hygiene per standing instruction); CODEOWNERS joint-owner handle deferred per brief.
- Task 3: task reviewer dispatched, agent `ses_deececbe7ffel35mCt1G59hy6p`, diff `1805482..ba2d015`.
- Task 3: review spec ✅, quality Approved. ⚠️ evidence resolved by reading `task-3-report.md` (RED compile errors, GREEN counts, fmt/wasm EXIT=0).
- Task 3: Ruling: CODEOWNERS second-owner rule stays a comment because the Linux owner's GitHub handle is not available; adding path rules requires a real handle. *Cost if wrong:* no automatic second reviewer on joint crates until M2; manual second approval is required meanwhile.
- Task 3: minor (deferred): `xtask/src/main.rs:167-168` silently ignores extra arguments after `bench-cold-start`; Task 10 must reject unexpected args/flags.
- Task 3: minor (deferred, scratch only): `task-3-report.md` mislabels the lockfile inclusion as a deviation; the global constraint requires it.
- Task 3: complete (commits `1805482..ba2d015`, review clean, 1 deferred code minor).
- Task 4: dispatched, BASE `ba2d015`, agent `ses_deecd9184ffeP52t6VTYiLa0Z4`.
- Task 4: implementer DONE_WITH_CONCERNS, commit `b25a1a3`; 2/2 trace tests, workspace check, wasm and fmt clean, six ordered trace lines observed.
- Task 4: Ruling: the OFL `NotoSans-Regular.ttf` from upstream `notofonts/noto-fonts` is accepted (same family/weight/licence as the intended Google Fonts path) — cost if wrong: a different glyph set would change text metrics slightly, but the family is identical.
- Task 4: Ruling: `frame_present` as a 1 ms timer after `frame_submit` is accepted because Slint 1.19.1 exposes no post-present hook — cost if wrong: reported p50 may differ from true compositor present by up to one frame; Task 10 must record this caveat in the bench results doc.
- Task 4: task reviewer dispatched, agent `ses_deebdba19ffeuDztCKAglNo5NX`, diff `ba2d015..b25a1a3`.
- Task 4: review spec ✅, quality Approved. ⚠️ evidence resolved by reading `task-4-report.md` (RED/GREEN output, fmt/wasm exit 0, six-line manual trace).
- Task 4: minor (deferred): `Cargo.toml:34` has a trailing space after `assert_cmd = "2"`; cosmetic TOML only.
- Task 4: complete (commits `ba2d015..b25a1a3`, review clean, 1 deferred minor).
- Task 5: dispatched, BASE `b25a1a3`, agent `ses_deeba84bcffeS2yq2cZ12AR6LT`.
- Task 5: implementer DONE_WITH_CONCERNS, commit `11ee553`; 6 bic-gui tests, full workspace green, fmt and wasm clean. `Cargo.lock` gained the expected `bic-core` path dependency line.
- Task 5: Ruling: a §7.5 warning must never be overwritten by the unreachable message — cost if wrong: a signed, unreachable PDF hides `signature_invalidated`, the exact core use case. Added `ViewState::unreachable_text` so both coexist; resumed same implementer before review, no new test count.
- Task 5: deferred: `show_folder = reached_all` is conservative for mixed batches; Task 8 may relax to any-Ok if desired.
- Task 5: carried forward: Task 7 must call `sync_window` with accumulated state after draining the channel.
- Task 5: follow-up DONE, commit `e723ae8`; 6 bic-gui tests, fmt and wasm clean.
- Task 5: task reviewer dispatched, agent `ses_deea910ddffe9uabQDkDecANRb`, diff `b25a1a3..e723ae8`.
- Task 5: review spec ✅, quality Approved. ⚠️ evidence resolved by reading `task-5-report.md` (RED/GREEN, 6 passed, fmt/wasm/workspace EXIT=0, follow-up EXIT=0).
- Task 5: minor (deferred): `main.rs:89` stage label lingers after `FileStarted` clears stage; Task 7 owns full binding.
- Task 5: minor (deferred): no test feeds `Finished` after an unreachable/warned file; implementation inspection confirms the banner survives.
- Task 5: minor (deferred): two byte-formatting helpers (`main.rs:122-128`, `state.rs:318-326`) diverge below 1000 bytes.
- Task 5: complete (commits `b25a1a3..e723ae8`, review clean, 3 deferred minors).
- Task 6: dispatched, BASE `e723ae8`, agent `ses_deea768b9ffeDMCsZ02j632HNF`.
- Task 6: implementer DONE_WITH_CONCERNS, commit `94da6b9`; 10 bic-gui / 140 workspace tests, fmt and wasm clean, malformed request exits 2 before window.
- Task 6: task reviewer dispatched, agent `ses_dee9e1322ffe3QE6qrc9Yj2JQw`, diff `e723ae8..94da6b9`.
- Task 6: review spec ✅, quality Approved. ⚠️ evidence resolved by reading `task-6-report.md` (RED errors, 10 passed, exit-2-before-window trace, fmt/wasm/workspace EXIT=0).
- Task 6: minor (deferred): unknown flags screened only in first position; bare mode is documented as all-paths.
- Task 6: minor (deferred): `config_file` infers base vs app dir from the directory name; a base literally named `BuiltInCompress` would skip a join level.
- Task 6: minor (deferred): BOM-prefixed request JSON is rejected; PowerShell 5.1 `utf8` callers would need a BOM strip.
- Task 6: minor (deferred): `--preset` requires at least one path and a later `--` is treated as a path.
- Task 6: complete (commits `e723ae8..94da6b9`, review clean, 4 deferred minors).
- Task 7: dispatched, BASE `94da6b9`, agent `ses_dee9ca1b3ffe77AhS4CNfnkMeA`.
- Task 7: implementer DONE_WITH_CONCERNS, commit `d2a33f0`; 13 bic-gui / 143 workspace tests, fmt/wasm clean, trace ordering confirmed. Concern: exit codes for unpinned combinations derived from CLI structure; empty→3 is explicitly pinned by the brief.
- Task 7: task reviewer dispatched, agent `ses_dee8cb3caffeuaKa81oDWK7AHQ`, diff `94da6b9..d2a33f0`.
- Task 7: review spec ✅, quality Approved. ⚠️ evidence resolved by reading `task-7-report.md` (13/143 passed, fmt/wasm EXIT=0, ordered BIC_TRACE capture with frame_present before all job stages).
- Task 7: minor (deferred, no change required): unpinned exit-code combinations for `Skipped` and `Ok` with `reached == false` are derived from CLI structure.
- Task 7: minor (deferred, no change required): `start` returns `Result` though it has no fallible input; interface is pinned.
- Task 7: complete (commits `94da6b9..d2a33f0`, review clean, 2 deferred notes).
- Task 8: dispatched, BASE `d2a33f0`, agent `ses_dee8b024effe9pC8wZyvuQzwQx`.
- Task 8: implementer DONE_WITH_CONCERNS, commit `a9af57b`; 15 bic-gui / 145 workspace tests, fmt and wasm clean.
- Task 8: Ruling: "Try harder" must open the Custom panel with target/allow-lower prefilled and wait for Compress — cost if wrong: spec §7.4's visible toggle is bypassed and heavier quality loss is applied without confirmation. `try_harder_launch` stays as the data mapping.
- Task 8: Ruling: "Show in folder" must reveal the produced output, not the input — cost if wrong: renamed/disambiguated outputs cannot be found. Added `ViewState::output_path`, overriding earlier no-new-fields guidance for this field only.
- Task 8: Ruling: three-button policy selector accepted because Slint 1.19.1's glyph embedder panics on `ComboBox` with the embedded font — cost if wrong: UI is not a dropdown, but policy values are unchanged.
- Task 8: carried forward: Task 9 dropped paths are a direct launch and must start immediately, not open Custom.
- Task 8: deferred minor: `explorer /select,` argument handling for paths containing spaces is unverified.
- Task 8: follow-up DONE, commit `e9c4588`; 15 bic-gui / 145 workspace tests, fmt and wasm clean.
- Task 8: task reviewer dispatched, agent `ses_dee4df867ffem93dOh9ynObFEJ`, diff `d2a33f0..e9c4588`.
- Task 8: review spec ✅ but quality Needs fixes — IMPORTANT: `main.rs:313-323` Cancel with no active job latches `stopping` forever (Custom pre-Compress and finished-result row); MINOR: `main.rs:77,136-141` lossy target prefill; MINOR (parked): relative output path with `explorer /select,`.
- Task 8: fix round 1/5 dispatched to original implementer `ses_dee8b024effe9pC8wZyvuQzwQx` with both fixable findings; test count intentionally rises to 16 gui / 146 workspace.
- Task 8: fix round 1/5 DONE, commit `b7f8a76`; 16/16 bic-gui tests (`cancel_without_a_job_does_not_latch_stopping` added), fmt/wasm clean; fix report evidences commands and output.
- Task 8: scoped re-review dispatched, agent `ses_dee400a60ffeDZjjd4nHs9UFO0`, fix diff `e9c4588..b7f8a76`.
- Task 8: re-review verdict — Important ADDRESSED (`state::request_cancel` + `job_active` guard, covering test), Minor prefill ADDRESSED (exact bare-byte prefill), no new breakage.
- Task 8: complete (commits `d2a33f0..b7f8a76`, 1 fix round, re-review clean, 1 parked minor: relative output path in `explorer /select,`).
- Task 9: dispatched, BASE `b7f8a76`, agent `ses_dee3ea86affeZzTnMx1MgE4PGM`.
- Task 9: implementer DONE_WITH_CONCERNS, commit `5ff0b32`; 18 bic-gui / 148 workspace tests, fmt/wasm clean, in-process HDROP verified.
- Task 9: Ruling: test-count estimate 17/147 was wrong (Task 8's fix added a test); authoritative totals are 18/148. No defect.
- Task 9: deferred minor: a genuine Explorer→window mouse drag was inconclusive in this display session; re-check one physical drag on an interactive desktop as a final acceptance step.
- Task 9: deferred minor: multiple drops in one 16 ms tick can replace `job_slot` without cancelling the prior worker; same restart behaviour already accepted in Task 8.
- Task 9: task reviewer dispatched, agent `ses_dee208491ffego2PWyCQpH4HyS`, diff `b7f8a76..5ff0b32`.
- Task 9: review spec ✅, quality Approved. ⚠️ evidence resolved by `task-9-report.md` (RED/GREEN, 18/148, fmt/wasm EXIT=0, in-process HDROP trace).
- Task 9: minor (deferred): no bounded retry when `window_handle()` is unavailable at the 1 ms checkpoint — drop silently dead on different timing/backends.
- Task 9: minor (deferred): blocking `.send()` in the `WM_DROPFILES` callback with a UI-thread pump can self-deadlock at ≥17 queued batches; use `try_send` or an unbounded channel.
- Task 9: minor (deferred): a drop during a running overwrites `job_slot` without cancelling the prior worker (same restart behaviour already accepted in Task 8).
- Task 9: complete (commits `b7f8a76..5ff0b32`, review clean, 3 deferred minors).
- Task 10: dispatched, BASE `5ff0b32`, agent `ses_dee1eca6affev4o9DJzkilAN8B`.
- Task 10: implementer DONE_WITH_CONCERNS, commit `99e87c6`; 149 workspace tests (3 xtask), fmt/wasm clean, p50 29.534 ms / p95 33.949 ms (target 150 ms, delta −120.466 ms).
- Task 10: deferred minor: temp request fixture is not removed if a bench run errors mid-way; no impact on successful runs.
- Task 10: task reviewer dispatched, agent `ses_dee11ba96ffedgIeVc5Pwp5V7x`, diff `5ff0b32..99e87c6`.
- Task 10: review spec ✅, quality Approved. ⚠️ evidence resolved by `task-10-report.md` (RED/GREEN, 149 tests, fmt/wasm EXIT=0, 50-launch bench output). Mojibake finding verified as a diff-rendering artifact: the on-disk results doc contains correct UTF-8 smart quotes.
- Task 10: minor (deferred): temp request fixture leaks if a bench run errors mid-way.
- Task 10: minor (deferred, by design): `bench_with` panics on a missing checkpoint; its pinned return type is `Vec<u64>`.
- Task 10: complete (commits `5ff0b32..99e87c6`, review clean, 2 deferred minors). All 10 plan tasks complete.
- Final whole-branch review dispatched, agent `ses_dee0fe777ffes1VwJb5WKfSCIW`, diff `5a02255..99e87c6`.
- Final review: no Critical; 2 Important (420×420 window violates ~420×180 in spec §9.1/design §6/plan Task 4; drop-handle install has no bounded retry though plan Task 9 required it); 6 Minor.
- Ruling: fix both Important findings plus the cheap minors (args checkpoint position, stale `Cargo.toml` comment provenance, trailing space, `Result` alias shadowing). One consolidated fix dispatch, one scoped re-review.
- Ruling: the `cfg` use in `config.rs`/`main.rs` for env-var and shell selection is an exempt portability branch required by binding §8.4/§3.1, not the banned platform logic in `bic-core`; record the exemption in the ledger, do not restructure. Cost if wrong: needless platform modules for two string selections.
- Ruling: canonicalising `output_path` for `explorer /select,` stays deferred (parked Task 8 minor); it does not affect the produced file and the absolute-path case is the common one. Cost if wrong: relative-path launches may not highlight the file in Explorer.
- Final: fix wave dispatched, agent `ses_dee0b9072ffehqbsZNYnk6xaPV`, BASE `99e87c6`.
- Final: fix wave DONE, commit `1671b12`; 149 workspace / 18 gui / 5 ipc tests, fmt and wasm EXIT 0. Manual window rectangles confirm 420×180 preset and 420×420 Custom/Try-harder. Physical drag still unexercised.
- Final: scoped re-review dispatched, agent `ses_dedbc4c9affeO71oyOeSqJHMTJ`, fix diff `99e87c6..1671b12`.
- Final: re-review verdict — all 6 findings ADDRESSED, no new Critical/Important breakage. M1 branch is clean at `1671b12`: 149 tests green, wasm exit 0, p50 29.534 ms / p95 33.949 ms, 10/10 tasks complete.
- Final: preserving this ledger to `docs/superpowers/2026-11-25-m1-sdd-ledger.md` before removing the git-ignored scratch workspace, matching the M0 convention.
- Controller note: final authoritative counts after Task 10 are 3 xtask / 149 workspace tests (the plan's 148 predates Task 8's fix-round test and this task's bench test).
