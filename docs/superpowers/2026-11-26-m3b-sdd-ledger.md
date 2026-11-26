# M3b — preserved SDD ledger

**Plan:** `docs/superpowers/plans/2026-11-26-m3b-modern-menu.md`.
**Authority:** `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md`
(M3b) and `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`
(binding).
**Worktree:** `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu`
**Branch:** `feat/m3b-modern-menu`.
**Base for execution:** `f38c06e` (spec `fb75273`, plan `f38c06e`, base
`78d7ccd`; clean; 149 workspace tests green). Execution method:
subagent-driven (operator-specified).

This ledger **preserves every controller ruling and every deferred minor** from
the controller progress ledger
(`.superpowers/sdd/2026-11-26-m3b-modern-menu/progress.md`), plus the spec's
R1–R13 with their cost-if-wrong values, plus the Task 7 escalations. Items are
recorded, not re-decided. Nothing here changes a contract.

## Environment notes (preserved)

- Every cargo command begins with `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.
- Only Windows PowerShell 5.1 is installed; no `bash` on this host, so the SDD
  skill's bash helper scripts were emulated with equivalent PowerShell
  operations in this worktree.
- `windres.exe`: `C:\Strawberry\c\bin\windres.exe`. `MakeAppx.exe`,
  `SignTool.exe`, `dumpbin.exe`, `iscc.exe` are NOT FOUND here — packaging
  validation is offline/VM.
- M1 baseline (2026-11-25): p50 29.534 ms; do not compare a 2026-11-26 binary
  to it.
- `cargo xtask bench-cold-start` rewrites the M1 bench doc; restore with
  `git checkout --` after each run.

## Spec rulings R1–R13 (from design §2, with cost if wrong)

| # | Ruling / finding | Cost if wrong |
| --- | --- | --- |
| R1 | **O3 resolved: Inno Setup** is the installer that lays down files and registers the signed sparse package. | Rewriting `setup.iss` in WiX/MSIX-only later; packaging delay. |
| R2 | **Dev signing:** locally generated self-signed certificate, Subject exactly `CN=Ronggo`, imported into `TrustedPeople`. Release certificate deferred and parameterized; `sign.ps1` asserts cert Subject == `Identity/@Publisher`. SmartScreen reputation is a documented release limitation, never bypassed. | Unsigned or mis-signed package fails `Add-AppxPackage` (0x800B0109) or is blocked on the VM; re-stamp two manifests and re-sign when a real cert arrives. |
| R3 | **M3a transition:** M3b install runs M3a `unregister.ps1`; uninstall reverses both. Legacy verbs are not kept. | No fallback if sparse registration fails on the VM; rollback is the documented legacy `register.ps1`. |
| R4 | **Target matrix: x64 only.** DLL architecture matches Explorer's for this matrix. ARM64 is a follow-up with its own package and VM checks. | ARM64 machines see no menu. |
| R5 | **One additive, optional field** `show_custom_ui: bool` (serde `default = false`) on `bic_ipc::Request`, honored by `bic-gui` as `ViewState.custom_visible = true`. `SCHEMA` stays 1; all existing callers unchanged. Needed because `state::initial_view` currently treats every `--request` launch as unattended, so `action:"custom"` alone cannot open the full GUI. | Touches the jointly-owned `bic-ipc` crate; the Linux collaborator must see the additive field. Without it the Custom verb opens the compact progress window with no target picker. |
| R6 | Design sections 1 and 2 approved by the operator before writing this spec. | — |
| R7 | **Thin shim approach:** Rust `windows-rs` `#[implement(IExplorerCommand)]`, one parameterized command class, children from `EnumSubCommands`. Rejected: C++/WinRT (new toolchain, breaks Rust-only seam) and full MSIX-only (contradicts binding §9.3). | A C++ toolchain or a spec deviation would be introduced. |
| R8 | **Verified manifest shape** (MS Learn; real-world VS Code / PowerToys / Zed / WinMerge / Sandboxie manifests): `desktop4:Extension Category="windows.fileExplorerContextMenus"` → `desktop4:FileExplorerContextMenus` → `desktop5:ItemType Type="*"` → `desktop5:Verb Id Clsid`. `desktop5:Extension` does not exist in the current schema; the brief's wording is interpreted as the `desktop4` extension with `desktop5` item/verb elements. | An invalid namespace breaks package registration; recorded here rather than silently guessed. |
| R9 | **`IExplorerCommand::GetCanonicalName` returns a GUID**, not a string (MS Learn; windows-rs `Result<GUID>`). `bic.root`, `bic.to500kb`, `bic.to1mb`, `bic.to2mb`, `bic.custom` are the manifest `Verb Id` and internal verb keys; the COM method returns a stable GUID and is not the carrier of those strings. | Confusing the two makes `EnumSubCommands` children unreachable or unverifiable. |
| R10 | Verification split: offline structural/export/JSON/timing/A/B here; runtime registration and menu checks only on a clean Win11 VM. No live HKCR/HKLM or elevated registration on the operator's host. | Claiming unverified runtime success, or mutating the operator's machine. |
| R11 | Work happens on `feat/m3b-modern-menu` in an isolated worktree; SDD ledger preserved under `docs/superpowers/`. Branch is never pushed, PR'd or merged without the operator's instruction. | Integration without operator consent. |
| R12 | PowerShell 5.1 only (`powershell.exe`; no `pwsh`); generated `.reg` files stay UTF-16LE from M3a. Every cargo command carries `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`. | Script or toolchain incompatibility on this host. |
| R13 | **SDK/Inno tools are absent on this development host** (`MakeAppx.exe`, `SignTool.exe`, `dumpbin.exe`, `iscc.exe` all NOT FOUND; `windres.exe` at `C:\Strawberry\c\bin\windres.exe`). Manifest packing, signing and Inno compilation are build-host/VM gates; offline substitutes are XML structural tests and a PE export-table parser. | Claiming a signed package was produced here, or leaving exports unverified. |

## Controller rulings from design approval and gates (1–10, preserved verbatim)

1. **Ruling (O3):** Inno Setup for the installer. *Cost if wrong:* rewrite packaging in WiX/MSIX-only.
2. **Ruling (signing):** self-signed dev cert with Subject `CN=Ronggo`; release cert deferred and
   parameterized; SmartScreen limitation documented, never bypassed. *Cost if wrong:* registration
   fails (0x800B0109) or re-stamp both manifests and re-sign when a real cert arrives.
3. **Ruling (M3a transition):** M3b install unregisters the legacy registry verbs; uninstall reverses.
   *Cost if wrong:* no fallback if sparse registration fails; rollback is documented legacy register.
4. **Ruling (target matrix):** x64 only; ARM64 deferred. *Cost if wrong:* ARM64 machines unsupported.
5. **Ruling (R5):** one additive field `show_custom_ui` (serde default false) on `bic_ipc::Request`,
   consumed by `bic-gui` to open the full GUI. *Cost if wrong:* Custom verb opens compact progress;
   Linux collaborator must see the field.
6. **Ruling:** design sections 1 and 2 approved before the spec was written; spec approved at
   `fb75273`; plan approved at `f38c06e`. *Cost if wrong:* implementation against an unapproved design.
7. **Ruling:** subagent `model` is omitted from every dispatch because the tool contract forbids
   setting it unless the operator names a model (M3a ledger ruling 4 precedent). *Cost if wrong:*
   higher cost; no functional risk.
8. **Ruling:** no `bash`; SDD workspace/brief/review-package operations are emulated in PowerShell
   with identical paths and content. *Cost if wrong:* drift from skill artifacts; paths are pinned here.
9. **Ruling:** Task 3's `Invoke` is a compile-time placeholder returning `E_NOTIMPL`; Task 4 replaces
   it with the real collect/write/spawn flow. Task 3 tests must not assert `Invoke` success.
   *Cost if wrong:* a task reviewer could read the placeholder as missing functionality.
10. **Ruling:** no live registry writes, elevated registration, signing with a real cert, or package
    installation occurs on this host; PS tests use preview modes. *Cost if wrong:* operator machine mutated.

## Pre-flight conflict scan (preserved findings)

| Pair | What one produces / the other consumes | Finding |
| --- | --- | --- |
| T1↔T2,T3,T4 | `Request.show_custom_ui` / JSON writer, Invoke, GUI view | Clean; exact field name and default pinned in Global Constraints. |
| T2↔T3 | `VerbKey`, `VerbSpec`, `spec`, `CHILDREN`, CLSIDs / COM command tree | Clean; signatures pinned in both Interfaces blocks. |
| T3↔T4 | `ExplorerCommand` placeholder `Invoke` / real collect+write+spawn | Ruling 9: placeholder returns `E_NOTIMPL`; T4 replaces it. |
| T2,T3↔T5 | dev/release CLSIDs and DLL names / manifest stamping and exports test | Clean; GUIDs pinned in Global Constraints and spec §5. |
| T5↔T6 | stamped `.msix` + manifest / signing, registration, Inno installer | Clean; Task 5 completes before Task 6. |
| T4↔T7 | `Invoke` / timing harness | Clean; harness runs after T4. |
| T1↔xtask | additive field / fixed bench `REQUEST_JSON` | Clean; `#[serde(default)]` keeps the old fixture valid. |
| All↔frozen seams | `bic-core`, CLI, schemas, exit codes untouched except R5 | Clean; wasm/fmt/workspace gates guard regressions. |

| Task | Self-consistency check |
| --- | --- |
| T1 | Four named tests map to the field, view, and existing literals. Clean. |
| T2 | Round-trip test uses dev-only `bic-ipc`; runtime deps stay `windows`-only. Clean. |
| T3 | Placeholder `Invoke` ruled (ruling 9); export test deferred to T5. Clean. |
| T4 | 500-path test writes one request; spawn test uses a nonexistent exe. Clean. |
| T5 | Both PS tests and icon test share the release build in Step 4. Clean. |
| T6 | Preview-mode tests prevent live writes; password env var never logged. Clean. |
| T7 | A/B restores M1 doc; invoke bench records rather than silently retargets the 5 ms target. Clean. |

## Controller rulings made during dispatch (preserved)

| Task | Ruling | Cost if wrong |
| --- | --- | --- |
| T2 | Committing `Cargo.lock` is required to keep the workspace lock in sync with the new `windows` dependency; it does not add a runtime dep. | Lock drift on CI. |
| T2 | `to_string_lossy()` path conversion accepted for ill-formed UTF-16 (unpaired surrogates cannot be represented in UTF-8 JSON); valid Unicode including 🚀 is preserved. Carried to T4 real-path test. | An exotic filename could resolve to U+FFFD and fail; VM checks use valid Unicode. |
| T3 | Direct `windows-core = "0.62"` is compliant — it is a windows-rs crate required by the `#[implement]` macro expansion, not a forbidden dependency. | None; runtime tree remains windows-rs-only. |
| T4 | The invoke timing harness belongs to Task 7 per the approved plan; Task 4 report's "Task 6" reference is a typo, not a scope change. | None. |
| T4 | Skipping unpaired-surrogate items is preferable to emitting a U+FFFD path that cannot resolve. | One exotic filename silently omitted from the batch; VM checks use valid Unicode. |
| T5 | Release `--publisher` warning (not enforcement) is correct because the release cert is deferred by R2; Task 6 must document passing the real Subject plus `BIC_APP_MANIFEST` when a release cert exists. | Identity mismatch 0x80073D54 on a real release. |
| T5 | Cargo emits `bic_win_shell.dll` while the manifest pins hyphenated names; Task 6 must stage a copy-rename and preserve the `Assets\` path casing. | COM class DLL path does not resolve. |
| T6 | The strengthened secret-logging gate is a superset of the requested fix; acceptable. | None; no production script changed. |

## Deferred minors (preserved, with carrying task)

| Task | Deferred minor | Disposition |
| --- | --- | --- |
| T1 | Frozen §8.1 JSON literal duplicated in two `roundtrip.rs` tests; adjacent and low risk. | Final review to triage. |
| T2 | `spec(Root)` sentinel action `""`/target `0` could render an invalid request if invoked; root must stay non-invokable. | Carried to T3; root refuses `Invoke` with `E_NOTIMPL`. |
| T3 | `GetModuleFileNameW` used a fixed 260-unit buffer and silently yielded an empty path on truncation; T4 should handle module-dir resolution robustly since spawn depends on it. | Carried to T4; `module_dir()` now grows the buffer until the path fits. |
| T3 | Unsupported IID returns `CLASS_E_CLASSNOTAVAILABLE` (spec §4.1 mandates this); `IEnumExplorerCommand::Next` assumes empty output slots; root child ordering asserted indirectly; `Ordering::Release` on counters; one test casts a raw pointer for a pointer-identity cache (no method invoked). | Accepted / final review. |
| T4 | Unpaired UTF-16 surrogate items are silently skipped (no diagnostic) while the batch still succeeds. | Accepted by the T4 ruling above. |
| T4 | Error-5 fallback verified by decision helper, not an end-to-end forced failure. | Deferred. |
| T4 | `module_dir` can still return an empty `PathBuf` on total `GetModuleFileNameW` failure or after its cap, yielding a relative exe path; rare. | Final review to triage. |
| T5 | Two CLSID constants (xtask and `verb.rs`) currently agree; xtask is std-only so a shared-value guard is future work. | Deferred. |
| T5 | `stamp_manifest` rejects any `@`, so a certificate Subject containing `user@host` would be rejected misleadingly; low impact. | Deferred. |
| T5 | No automated test of release `--publisher` override against the embedded GUI identity manifest. | Carried to T6/T7; still unexecuted here (VM gate). |
| T6 | Dev PFX with private key persists in `%TEMP%` (only `.cer` deleted). | Deferred. |
| T6 | `unregister-sparse.ps1` accepts any `-PackageName` despite its "exactly BuiltInCompress" header; installer always passes the correct one. | Deferred. |
| T6 | README dev example omits SDK tool path overrides (`-MakeAppxPath`/`-SignToolPath`). | Deferred. |
| T6 | MakeAppx output defaults inside its own source directory, so a rebuild can fold a prior `.msix` into the new package. | Deferred. |

## Dispatch log (preserved outcome record)

| Task | Outcome | Commits |
| --- | --- | --- |
| T1 | Implementer DONE (RED E0609/E0560 → GREEN 152/152, fmt clean); spec ✅, quality Approved; one deferred minor. | `f38c06e..496d3a6` |
| T2 | Implementer DONE (RED compile failure → GREEN 7/7, fmt clean, windows-rs-only runtime tree); spec ✅, quality Approved; two deferred minors. | `496d3a6..f2ab101` |
| T3 | Implementer DONE (RED→GREEN 18/18, fmt clean); spec ✅, quality Approved; deferred minors listed above. | `f2ab101..7c4bd76` |
| T4 | Implementer DONE (28/28, fmt clean); spec ⚠️ (only the < 5 ms measurement) resolved as a planned deferral to T7; quality Approved. | `7c4bd76..d046a00` |
| T5 | Implementer DONE (xtask 6/6, manifest/exports/icon PS tests, workspace tests, fmt, release build all exit 0); spec ✅, quality Approved; three deferred minors. | `d046a00..93558d1` |
| T6 | Implementer DONE; review ⚠️ Needs fixes (Important: secret-logging assertion missed `$pfxSecret`); 1 fix round, scoped re-review ADDRESSED; quality clean; four deferred minors. | `93558d1..8f6bdf4..1e0f986` |
| T7 | Implementer DONE (RED absent-target + RED E0433 scaffold → GREEN harness; A/B same-session; all offline gates); see escalations below. | `1e0f986..(this commit)` |

## Task 7 escalations and new rulings

| # | Ruling / finding | Cost if wrong |
| --- | --- | --- |
| T7-1 | **ESCALATION — `Invoke` p50 exceeds the 5 ms target.** Final run: p50 **10.897 ms (10897 us)**, p95 **13.210 ms (13210 us)** over 100 calls on a real 500-item `IShellItemArray`; 100/100 calls returned `S_OK`. Two earlier runs measured p50 8.207 ms and 8.151 ms, so the target is missed consistently, not by a single outlier. The number is recorded here; the contract is **not** retargeted. The likely dominant cost is the real `CreateProcessW` of the staged GUI stub plus 500 COM `GetDisplayName` calls and the request-file write. | Claiming compliance that was not measured, or silently changing the < 5 ms contract. Operator/owner must decide whether to optimise the hot path or formally revise the target; the VM checks will show whether Explorer tolerates the observed latency. |
| T7-2 | Same-session A/B: control binary built from `78d7ccd` in a temporary detached worktree, both binaries measured back-to-back from the M3b worktree with `cargo xtask bench-cold-start --launches 50 --binary <absolute exe>`; control p50 33.055 ms / p95 41.448 ms, M3b p50 31.355 ms / p95 34.341 ms, deltas −1.700 ms / −7.107 ms. M1 doc restored with `git checkout --` after each run; control worktree removed. The stale 29.534 ms M1 baseline is never used as a regression comparator. | Attributing a cross-session/host difference to M3b; leaving the M1 doc modified or a stray worktree. |
| T7-3 | The harness stages a copy of itself as `bic-gui.exe` in its module directory and sets an inherited env var so the child exits immediately: real `CreateProcessW` is preserved, no engine job runs and no child processes linger. Request files, source files and the staged stub are removed at the end. | Orphaned processes/GUI windows, or a measurement that omits the real spawn path. |
| T7-4 | No live registration, elevated operation, signing, package installation or VM check was performed on this host (R10/R13). All clean-VM items in `docs/superpowers/2026-11-26-m3b-vm-checklist.md` are reported as **unexecuted**, with the M3a supersession map explicit. | Claiming unverified runtime success or mutating the operator's machine. |
| T7-5 | `cargo fmt --all` was applied to the new example (first `--check` failed on line wrapping); re-check exit 0. All 183 workspace tests pass; wasm check and release workspace build exit 0; all five PS tests pass. | Shipping an unformatted example or an unmeasured gate. |

## Final status

- Offline gates: `cargo test --workspace` 183/183, `cargo fmt --all -- --check`
  exit 0, `cargo check -p bic-core --target wasm32-unknown-unknown` exit 0,
  `cargo build --release --workspace` exit 0, PS
  `manifest`/`exports`/`icon`/`package`/`registration` tests all exit 0.
- `Invoke` target: **MISSED (escalated, T7-1)** — no silent retarget.
- Cold-start A/B: no measured regression; M1 evidence restored.
- Clean-VM items: **unexecuted**, operator-run.
- Branch not pushed, no PR opened, nothing merged.
