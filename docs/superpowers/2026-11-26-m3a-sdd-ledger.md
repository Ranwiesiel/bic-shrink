# SDD ledger — plan: docs/superpowers/plans/2026-11-26-m3a-registry-menu.md

Worktree: `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3a-registry-menu`
Branch: `feat/m3a-registry-menu`
BASE for execution: `b7b0b38` (origin/main == local main; clean; 149 workspace tests green)
Specs: `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md` (M3a authority) and
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (binding authority).
Execution method: subagent-driven (chosen by the human partner).

## Environment notes

- Every cargo command must begin with `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.
- Native OpenCode worktree creation produced a detached HEAD; branch `feat/m3a-registry-menu` was attached at `b7b0b38` before any commit.
- `windres.exe` verified at `C:\Strawberry\c\bin\windres.exe`; `-O coff` and `-F pe-x86-64` are supported targets per `--help`.
- Only Windows PowerShell 5.1 is installed (`powershell.exe`); there is no `pwsh`. Python 3.11.9 is available for one-time icon generation.
- `cargo xtask bench-cold-start` writes `docs/superpowers/2026-11-25-m1-cold-start-bench.md` unconditionally; that file must be restored after any M3a bench run.
- M1 baseline first frame: p50 29.534 ms / p95 33.949 ms (150 ms target).

## Controller rulings from design approval

1. **Ruling (O2):** exact top-level menu label is `"Built-in Compress"` (operator, verbatim). *Cost if wrong:* user-visible label contradicts the product name.
2. **Ruling:** children go under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell`, deviating from the brief's `HKLM\SOFTWARE\Classes\...`. *Cost if wrong:* subcommands do not resolve; evidence is a read-only `Test-Path` on this Win11 host, MS Learn's `SubCommands` example and real-world `.reg` files.
3. **Ruling:** verification = offline structural tests + icon validation + clean-VM checklist; no live registry writes or elevated registration on the operator's host. *Cost if wrong:* mutating the operator's machine or claiming unverified runtime success.
4. **Ruling:** icon resource compiled by invoking `windres.exe` from `build.rs`; no new crate.
5. **Ruling:** MS Learn documents `%1` as the standard placeholder, with extra selected paths appended as separate argv elements by the shell; use `%1`, never `%*`.
6. **Ruling:** legacy `Player` verbs cap at 100 items (MS Learn); the 32,767-character command-line risk is escalated in the VM checklist, not silently redesigned into an M3b contract.
7. **Ruling:** controller correction to spec §6 — validate resource 101 with `LoadLibraryEx` + `LoadImage(MAKEINTRESOURCE(101))` rather than `ExtractIconEx`, which can return a fallback icon when the resource is absent.
8. **Ruling:** spec written and committed at `7fc0746`; operator approved it before planning.

## Rulings made before execution

1. **Ruling:** the `.reg` test uses a Unicode install path containing a space (`D:\Bic 🚀`) so escaping is exercised. *Cost if wrong:* a path with spaces or Unicode silently breaks the menu.
2. **Ruling:** `unregister.ps1` does not require `bic-gui.exe` to exist. *Cost if wrong:* cleanup fails after uninstall removed the binary.
3. **Ruling:** PS 5.1 `.reg` output uses `Set-Content -Encoding Unicode` (UTF-16LE). *Cost if wrong:* `reg.exe import` rejects or misreads the payload.
4. **Ruling:** subagent `model` is omitted because the tool contract forbids setting it unless the operator asks for a specific model; agents inherit the session model.

## Pre-flight conflict scan

Cross-task rows (shared file or interface):

| Pair | What one produces / the other consumes | Finding |
|---|---|---|
| T1↔T2,T3 | Icon resource ID 101 / registry `Icon` string | Clean; path string is just text, no build coupling. |
| T2↔T3 | Exact five key paths from register payload / removal stubs | Clean; both pinned in spec §4 and task tests. |
| T2,T3↔T4 | Script interfaces / offline tests and docs | Clean; `-InstallDir`/`-RegFile` pinned in Interfaces blocks. |
| T1,T4↔bench | Release binary / icon test and cold-start check | Clean; bench restores M1 doc per T4 Step 3. |
| All↔frozen seams | No task edits `bic-core`, `bic-ipc`, `bic-cli`, schemas or exit codes | Clean; wasm/fmt gates guard regressions. |

Self-consistency rows (one per task):

| Task | Check |
|---|---|
| T1 | ICO has two entries; test asserts 32×32 and resource 101; windres flags verified. Clean. |
| T2 | Exact parent values, four command strings with `%1`, no COM/package text. Clean. |
| T3 | Five removal stubs; exactly five `[`-prefixed lines; no re-addition. Clean. |
| T4 | Docs pinned; bench restoration guard explicit; M3a results in a new doc. Clean. |

## Dispatch log

- Task 1: dispatched implementer, BASE `d47a5a1`, agent `ses_de89a1c9fffekun4oEVvf6vAYv`; brief `.superpowers/sdd/2026-11-26-m3a-registry-menu/task-1-brief.md`.
- Task 1: implementer DONE, commit `8d73403`; RED exit 1 (ICO missing) → GREEN exit 0 (32×32 ICO loads, resource 101 resolves); fmt clean, 149/149 workspace tests, wasm exit 0.
- Task 1: task reviewer dispatched, agent `ses_de88d1f1bffeON6mpU0pos4pFu`, diff `d47a5a1..8d73403`.
- Task 1: review spec ✅, quality Approved. ⚠️ ICO internals resolved by controller byte check: 2 entries, 32-bpp, 32×32 first (offset 38), 16×16 second (offset 4302). ⚠️ TDD/negative-control evidence read from `task-1-report.md` (RED exit 1, GREEN exit 0, resource-less control error 1813). ⚠️ `-101` consumption confirmed pinned in Task 2 brief.
- Task 1: minor (deferred): reported `reached_all` and unused workspace-dep warnings are pre-existing; no diff touches their sources.
- Task 1: minor (deferred, plan-mandated): `-F pe-x86-64` is hard-coded; correct for the declared x64 GNU target, would need deriving from `CARGO_CFG_TARGET_ARCH` for ARM64 (M3b/out of scope).
- Task 1: minor (deferred): `rerun-if-changed` emitted only on Windows; `slint_build` covers current Slint inputs, no present gap.
- Task 1: minor (deferred): ICO generator not committed; regeneration must keep 32×32 as entry 0 or `icon.test.ps1` fails deterministically.
- Task 1: complete (commits `d47a5a1..8d73403`, review clean).
- Task 2: dispatched implementer, BASE `8d73403`, agent `ses_de88b4894ffe03qcSoyPx5eIop`; brief `.superpowers/sdd/2026-11-26-m3a-registry-menu/task-2-brief.md`.
- Task 2: implementer DONE_WITH_CONCERNS, commit `38cb098`; RED exit 1 (missing script) → GREEN exit 0; 149/149 workspace tests, fmt clean, wasm exit 0.
- Task 2: Ruling: isolated throwaway HKCU probe keys under `HKCU\Software\BicStarProbe` are acceptable diagnostics — they were immediately removed with residue verified `False`, and no live HKCR/HKLM was touched. *Cost if wrong:* a stray HKCU diagnostic key, already verified absent.
- Task 2: environment note: implementer installed the `rustfmt` component and used the GNU toolchain override to run verification; no repo files were changed for this.
- Task 2: task reviewer dispatched, agent `ses_de8836480ffejnd7uoS3rcuyZU`, diff `8d73403..38cb098`.
- Task 2: review spec ✅, quality Approved. ⚠️ HKLM live writes → clean-VM handoff (R3). ⚠️ blob encoding resolved by controller raw `git show` byte check: both files carry UTF-8 BOM `efbbbf`, U+1F680 present in the test, U+2026 present in both, no U+FFFD. ⚠️ `regedit.exe` import acceptance belongs to the VM checklist.
- Task 2: minor (deferred): pre-existing `unused crate dependency` warnings for `rayon`/`thiserror`; diff adds only two `.ps1` files.
- Task 2: minor (deferred): verbatim verification commands need the GNU toolchain override and `rustfmt` component in this environment; no repo change.
- Task 2: minor (deferred, plan-mandated): test uses fixed `D:\Bic 🚀` install literal and creates a zero-byte stub there; host needs a writable D: drive.
- Task 2: complete (commits `8d73403..38cb098`, review clean).
- Task 3: dispatched implementer, BASE `38cb098`, agent `ses_de8815248ffe0boRYKzXe7F31k`; brief `.superpowers/sdd/2026-11-26-m3a-registry-menu/task-3-brief.md`.
- Task 3: implementer DONE_WITH_CONCERNS, commit `6f60f7a`; RED exit 1 (missing script) → GREEN exit 0; 149/149 workspace tests, fmt and wasm exit 0. Concerns are the already-ruled environment/VM items.
- Task 3: task reviewer dispatched, agent `ses_de87a4e88ffemEp3Lg3fhlT5kd`, diff `38cb098..6f60f7a`.
- Task 3: review spec ✅, quality Approved. ⚠️ live HKLM branch → VM checklist (R3). ⚠️ encoding/evidence resolved by controller checks: committed blobs carry UTF-8 BOM and no U+FFFD; generated `.reg` has UTF-16LE BOM `FF-FE`, five removal stubs and zero re-additions.
- Task 3: minor (deferred): `D:\already-uninstalled` lacks a precondition asserting `bic-gui.exe` is absent there.
- Task 3: minor (deferred): test only inspects `[`-prefixed lines; a stray value line in the `.reg` would pass.
- Task 3: minor (deferred): `Cannot find path` message fallback could misclassify an unrelated error as benign; low risk on this path.
- Task 3: minor (deferred): `-RegFile ''`/`$null` produces an opaque `Set-Content` failure; consistent with `register.ps1`.
- Task 3: complete (commits `38cb098..6f60f7a`, review clean).
- Task 4: dispatched implementer, BASE `6f60f7a`, agent `ses_de878c45cffeGn9JvwJrtp1noI`; brief `.superpowers/sdd/2026-11-26-m3a-registry-menu/task-4-brief.md`.
- Task 4: implementer DONE_WITH_CONCERNS, commit `75ff35c`; offline gate all exit 0 (149 tests, fmt, wasm, both PS tests); bench p50 39.359 / 36.908 ms, p95 44.919 / 40.723 ms; M1 evidence restored and absent from `git status`. Concern: >10% vs M1 baseline in both runs.
- Task 4: Ruling: the >10% threshold breach is NOT M3a-attributable. Controller ran a same-session A/B on this host — control `main` binary at `b7b0b38` with no icon resource: p50 37.517 ms / p95 42.257 ms; M3a binary with resource 101: p50 37.247 ms / p95 41.063 ms. M3a is within noise and marginally faster. The M1 29.534 ms baseline was recorded 2026-11-25 under different host state; comparing a 2026-11-26 binary to it conflates environment with the change. Absolute 150 ms cap passes in every run. *Cost if wrong:* a real regression shared by both binaries would be masked — but A/B isolates the only code difference (resource embedding), which adds no runtime work; VM checklist still records first-frame timing. M1 evidence was restored after each controller bench run (status clean apart from this ledger).
- Task 4: controller follow-up DONE, commit `b1d5614`; cold-start doc corrected to the A/B ruling with historical runs retained; no bench re-run.
- Task 4: task reviewer dispatched, agent `ses_de872b801ffeWcZiuAGMuG5FEa`, diff `6f60f7a..b1d5614`.
- Task 4: review spec ✅, quality Approved. ⚠️ gate exit codes/149-test count resolved from `task-4-report.md` evidence. ⚠️ 18 VM runtime steps remain operator-only handoff. ⚠️ M1-doc restoration/branch state confirmed by controller `git status` (clean apart from this ledger).
- Task 4: minor (deferred): `docs/superpowers/2026-11-26-m3a-cold-start-check.md:51` p95 delta row divides by the p50 M1 baseline (29.534 ms) instead of M1 p95 (33.949 ms); correct values 10.970 ms (+32.31%) and 6.774 ms (+19.95%). Section is marked superseded; final review to triage.
- Task 4: minor (deferred): reported `rayon`/`thiserror` warnings, LF→CRLF Git warnings, and a PowerShell `&&` commit-command retry are pre-existing/environment noise; all commands exited 0.
- Task 4: complete (commits `6f60f7a..b1d5614`, review clean). All 4 plan tasks complete.
- Final whole-branch review dispatched, agent `ses_de870da60ffeQq2L8VejU20fB4`, diff `b7b0b38..b1d5614` (7 commits).
- Final review: no Critical; 2 Important (committed ledger still scaffold — controller updates were uncommitted; spec §6 still names superseded `ExtractIconEx`); 8 Minor. Reviewer triage: none of the deferred minors are merge blockers; recommended p95 arithmetic fix and cheap payload-test hardening.
- Final: one consolidated fix wave dispatched, agent `ses_de86e5d8cffe4fc4gOihskg5KO`, covering both Important items plus the recommended cheap minors; BASE `b1d5614`.
- Final: fix wave DONE, commits `095f1da` (ledger preserved), `056bbdf` (spec §6 aligned), `0d17150` (doc/payload-test hardening); registration/icon/fmt/workspace(149)/wasm all exit 0; bench not re-run; M1 bench doc untouched. Controller raw-byte check confirms no U+FFFD in the committed ledger.
- Final: scoped re-review dispatched, agent `ses_de86a8bf5ffew7wNrzxPUXXHsG`, fix diff `b1d5614..0d17150`.

## VM-only checks the operator must run (none executed on this host)

Source: `docs/superpowers/2026-11-26-m3a-vm-checklist.md`. Every item below is an
unchecked runtime step for a clean Windows 11 VM. The development host performed
only offline structural tests, icon validation and the cold-start bench; no live
HKCR/HKLM writes or elevated registration occurred here, and no VM step below was
executed or claimed as verified. Record observations at handoff; any failure
stops M3a and is escalated.

1. Provision a clean Win11 VM with no prior M3a registration or leftover `BuiltInCompress` / `Bic*` CommandStore keys, place the built release `bic-gui.exe` in the intended install directory, and restart so Explorer caches no stale verbs.
2. From an elevated PowerShell 5.1 prompt, run `register.ps1 -InstallDir '<install>'` (admin token required); confirm exit 0.
3. Restart Explorer after registration (`Stop-Process -Name explorer -Force`) and confirm the shell reloaded the verb entries.
4. Right-click a `.pdf`, open **Show more options**, and confirm the parent menu **Built-in Compress** appears.
5. Confirm the parent appears for all other supported extensions: `.jpg`, `.jpeg`, `.png`, `.webp`.
6. Confirm the parent is **absent** on `.zip` (`AppliesTo`).
7. Confirm the parent shows the icon resolved from resource `-101` of `bic-gui.exe` (not blank or a fallback icon).
8. Confirm the submenu contains exactly the four verbs in order: `To 500 KB`, `To 1 MB`, `To 2 MB`, `Custom…` (Unicode ellipsis).
9. Select multiple supported files, invoke one preset, and confirm all selected paths arrive in a single invocation as separate argv elements (`--preset 500k -- "p1" "p2" …`), not one invocation per file and not one quoted string (`MultiSelectModel = Player`, `%1`).
10. Run each preset (`500k`, `1m`, `2m`) on a sample file; confirm the expected compressed output and the compact progress skeleton (not the full GUI).
11. Run **Custom…**; confirm the full GUI opens with the selected path(s) pre-filled and no preset applied (bare `"%1"` argv form).
12. Repeat a preset and Custom on paths with spaces and Unicode (e.g. `C:\Bic 🚀\a file.pdf`); confirm end-to-end success with the path intact.
13. Probe a large selection and record the threshold against the 32,767-character `CreateProcess` limit and the 100-item legacy `Player` cap; if invocation fails, stop and escalate for an M3b request-JSON decision rather than changing the M3a argv contract.
14. From an elevated prompt, run `unregister.ps1 -InstallDir '<install>'`; confirm exit 0, restart Explorer, and confirm the parent and all four verbs are gone from previously supported files.
15. Inspect the registry and confirm no residue: the parent `HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress` and the four `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic*` children are absent, and no sibling/parent key was removed.
16. Confirm `bic-gui.exe` was not copied, moved, modified or removed by registration or unregistration.
17. Attach the recorded observations (including the large-selection threshold and any failures) to this ledger at handoff.
18. Do not push the branch or open a PR without the operator's instruction.
