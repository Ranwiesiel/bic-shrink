# M3b Modern Context Menu Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship a thin, signed Windows Shell COM shim that puts the four Built-in Compress verbs in the top-level Windows 11 context menu and launches `bic-gui` through one request-JSON invocation.

**Architecture:** A `cfg(windows)` `cdylib` implements `IClassFactory` + `IExplorerCommand` with `windows-rs`, holds no engine code, and is hosted by a packaged `com:SurrogateServer`. A sparse package supplies identity to the shim and to `bic-gui`; Inno Setup lays down the binaries, signs/registers the package, and applies the ruled M3a unregistration.

**Tech Stack:** Rust stable-x86_64-pc-windows-gnu, `windows` 0.62 (`#[implement]`), PowerShell 5.1, MSIX sparse package, Inno Setup script, xtask (std-only).

**Spec:** `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md` (authority; read it with this plan). Binding spec: `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`.

## Global Constraints

- Every cargo command starts with `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.
- `bic-win-shell` runtime dependencies are `windows` only: no `bic-core`, no `bic-ipc`, no `serde`, no compression code, no config reads. A `[dev-dependencies]` entry on `bic-ipc` for the JSON round-trip test is test-only and must not appear in the cdylib's runtime deps.
- `SCHEMA` stays 1; exit codes 0/1/2/3/4, output naming, and the `bic_ipc` wire contract are unchanged except the additive `show_custom_ui` field.
- Menu label is exactly `Built-in Compress`; verb keys are `bicRoot`, `bic.to500kb`, `bic.to1mb`, `bic.to2mb`, `bic.custom`, in that order.
- Targets: 512000 / 1048576 / 2097152 bytes; Custom prefills 1048576 and sets `show_custom_ui: true`.
- `origin` is exactly `win-shell`; GUI is launched as `bic-gui.exe --request <path>` only.
- `Invoke` returns in < 5 ms; `GetState` performs zero I/O.
- Dev cert Subject is exactly `CN=Ronggo`; dev CLSID `d6f197f4-302b-4bda-9c9b-bd6300c919d3`, release CLSID `cfe6cc55-6cc5-4b21-a486-57a490f1e122` — both committed constants.
- x64 only; ARM64 is out of scope.
- Only PowerShell 5.1 (`powershell.exe`); generated `.reg` files remain UTF-16LE.
- Icon resource 101 stays embedded in `bic-gui.exe`; do not duplicate or renumber it.
- No live HKCR/HKLM writes or elevated registration on the operator's host; no network code; no push, PR, or merge without the operator's instruction.
- `cargo xtask bench-cold-start` rewrites `docs/superpowers/2026-11-25-m1-cold-start-bench.md`; restore it with `git checkout -- <path>` after every run.

## Review Focus

These five failure modes are not fully covered by any single task's happy path; each has a pinned test in the owning task below.

1. **500-file multi-select** must produce ONE invocation with 500 paths in a request JSON, not argv and not N launches — Task 4 test `invoke_with_500_paths_writes_one_request`.
2. **Paths with spaces, Unicode, quotes, and backslashes** must survive SIGDN fallback and JSON escaping — Task 2 test `render_escapes_paths` and Task 4 test `collect_paths_unicode_and_spaces`.
3. **`show_custom_ui` absent from older callers** must default to `false`, while the Custom verb sets it `true` and opens the full GUI — Task 1 tests `missing_field_defaults_false` / `custom_request_opens_full_gui`; Task 2 test `custom_json_sets_flag`.
4. **Identity mismatch** (publisher, CLSID, DLL name, side-by-side `msix` values) makes registration fail with 0x80073D54 — Task 5 tests `stamped_manifest_has_no_tokens` / `msix_metadata_matches_identity`.
5. **Virtualized writes** ("said it worked, no file") happen without `unvirtualizedResources` — Task 5 test `sparse_capabilities_present`; runtime confirmation stays on the VM checklist (Task 7).

---

### Task 1: Additive GUI customization flag

**Files:**
- Modify: `crates/bic-ipc/src/lib.rs`
- Modify: `crates/bic-gui/src/state.rs`
- Modify: `crates/bic-ipc/tests/roundtrip.rs`, `crates/bic-gui/src/argv.rs`, `crates/bic-gui/src/job.rs` (existing `Request { … }` literals)
- Test: `crates/bic-ipc/tests/roundtrip.rs`, `crates/bic-gui/src/state.rs` tests

**Interfaces:**
- Consumes: `bic_ipc::Request` (schema 1), `crate::argv::Launch` in `bic-gui`.
- Produces: `Request.show_custom_ui: bool` with `#[serde(default)]`; `state::initial_view` sets `custom_visible` for `Launch::Request` when that flag is true.

- [ ] **Step 1: Write the failing tests**

In `crates/bic-ipc/tests/roundtrip.rs`, add `missing_field_defaults_false`: deserialize JSON identical to the existing fixture but without `show_custom_ui`, assert the field is `false`; then deserialize the same JSON with `"show_custom_ui":true` and assert `true`. In `crates/bic-gui/src/state.rs` tests, add `custom_request_opens_full_gui`: construct `Launch::Request` with `show_custom_ui: true` and assert `initial_view(&launch).custom_visible == true`; add the `false` counterpart and keep the existing bare-`Custom` assertion.

- [ ] **Step 2: Run the tests to verify they fail**

Run: pinned-prefix `cargo test -p bic-ipc --test roundtrip missing_field_defaults_false` and `cargo test -p bic-gui custom_request_opens_full_gui`
Expected: compile error — field does not exist / assertion fails.

- [ ] **Step 3: Implement the field and the view mapping**

Add `#[serde(default)] pub show_custom_ui: bool` to `Request` in `crates/bic-ipc/src/lib.rs`. In `initial_view`, extend `custom_visible` with `|| matches!(launch, Launch::Request(r) if r.show_custom_ui)`. Add `show_custom_ui: false` to the three existing `Request { … }` test literals identified in the file map. Do not change `SCHEMA` or any exit code.

- [ ] **Step 4: Run the tests to verify they pass**

Run: pinned-prefix `cargo test --workspace`
Expected: all 149 existing tests plus the new ones pass.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-ipc/src/lib.rs crates/bic-ipc/tests/roundtrip.rs crates/bic-gui/src/state.rs crates/bic-gui/src/argv.rs crates/bic-gui/src/job.rs
git commit -m "feat(m3b): add additive show_custom_ui request field"
```

---

### Task 2: Thin crate foundation, verb table, and request JSON writer

**Files:**
- Create: `crates/bic-win-shell/Cargo.toml`, `crates/bic-win-shell/src/lib.rs`, `crates/bic-win-shell/src/verb.rs`, `crates/bic-win-shell/src/request.rs`
- Test: `crates/bic-win-shell/src/verb.rs` and `src/request.rs` `#[cfg(test)]` modules

**Interfaces:**
- Consumes: nothing from the workspace at runtime; `bic-ipc` as a **dev-dependency only** for the round-trip assertion.
- Produces: `VerbKey` (`Root`, `To500Kb`, `To1Mb`, `To2Mb`, `Custom`), `VerbSpec { key, title, target_bytes, action, show_custom_ui }`, `pub fn spec(key: VerbKey) -> VerbSpec`, `pub const CHILDREN: [VerbKey; 4]`, `DEV_CLSID`/`RELEASE_CLSID` as `windows::core::GUID` constants using the values in Global Constraints; `RequestSpec { action: &'static str, target_bytes: u64, paths: Vec<PathBuf>, show_custom_ui: bool }`, `pub fn render(spec: &RequestSpec) -> String`, `pub fn escape_json(value: &str) -> String`.

- [ ] **Step 1: Write the failing tests**

`verb.rs`: assert `spec(VerbKey::To500Kb).target_bytes == 512000`, titles equal exactly `To 500 KB` / `To 1 MB` / `To 2 MB` / `Custom…`, root title `Built-in Compress`, `CHILDREN` order, and the two CLSID constants' `to_u128()` values.
`request.rs`: `render_escapes_paths` — render a spec with a path containing a space, `🚀`, `"`, and `\`, assert the exact JSON string (key order: `schema`, `action`, `target_bytes`, `policy`, `paths`, `origin`, `show_custom_ui`; `schema: 1`, `policy: "auto"`, `origin: "win-shell"`). `custom_json_sets_flag` — `Custom` spec has `"show_custom_ui":true`; preset has `false`. `roundtrip_through_bic_ipc` — `serde_json::from_str::<bic_ipc::Request>(&render(&spec))` succeeds with schema 1, `Origin::WinShell`, and identical paths.

- [ ] **Step 2: Run the tests to verify they fail**

Run: pinned-prefix `cargo test -p bic-win-shell`
Expected: FAIL — crate/target does not exist yet.

- [ ] **Step 3: Create the crate and implement the two modules**

`Cargo.toml`: `[lib] crate-type = ["cdylib", "rlib"]`, `windows = { version = "0.62", features = ["Win32_Foundation", "Win32_System_Com", "Win32_UI_Shell"] }` as the only runtime dependency, `serde_json` and `bic-ipc` under `[dev-dependencies]`. `lib.rs` is `#[cfg(windows)]` with `pub mod verb; pub mod request;` and no engine imports. `render` writes the fixed key order without `serde`; `escape_json` handles `"`, `\`, and control characters.

- [ ] **Step 4: Run the tests to verify they pass**

Run: pinned-prefix `cargo test -p bic-win-shell`
Expected: all new tests pass; `cargo tree -p bic-win-shell --edges normal` shows only `windows` and its transitive deps.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-win-shell
git commit -m "feat(m3b): scaffold thin shell crate with verb table and request JSON"
```

---

### Task 3: COM exports, class factory, and command tree

**Files:**
- Create: `crates/bic-win-shell/src/factory.rs`, `crates/bic-win-shell/src/command.rs`, `crates/bic-win-shell/src/enumerator.rs`
- Modify: `crates/bic-win-shell/src/lib.rs`
- Test: `#[cfg(test)]` modules in the new files

**Interfaces:**
- Consumes: `VerbKey`, `VerbSpec`, `spec`, `CHILDREN`, `DEV_CLSID`, `RELEASE_CLSID` (Task 2).
- Produces: `#[no_mangle] extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT`; `DllCanUnloadNow() -> HRESULT`; `ClassFactory` implementing `IClassFactory_Impl`; `ExplorerCommand { verb: VerbKey }` implementing `IExplorerCommand_Impl`; `CommandEnum` implementing `IEnumExplorerCommand_Impl`.

- [ ] **Step 1: Write the failing tests**

Assert: `DllGetClassObject` with `DEV_CLSID`/`IID_IClassFactory` returns `S_OK` and a non-null factory; an unknown CLSID returns `CLASS_E_CLASSNOTAVAILABLE`; `DllCanUnloadNow` is `S_FALSE` while a factory is held and `S_OK` after release. Through the factory, `CreateInstance` yields a root command whose `GetFlags()` contains `ECF_HASSUBCOMMANDS`, `GetTitle()` is `Built-in Compress`, and `EnumSubCommands().Next` returns exactly four commands with titles in the Task 2 order. Child `GetFlags()` is 0; `GetCanonicalName()` returns the same stable GUID as the CLSID; `GetState(array, false)` returns `ECS_ENABLED` for two consecutive calls with the same array pointer. `GetToolTip()` returns `E_NOTIMPL`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: pinned-prefix `cargo test -p bic-win-shell`
Expected: FAIL — exports and COM types are absent.

- [ ] **Step 3: Implement the COM surface**

Use `windows::core::implement` on `ClassFactory`, `ExplorerCommand`, `CommandEnum`. Maintain module-level `AtomicIsize` live-object and lock counts; `DllCanUnloadNow` checks both. Store `RefCell<Option<(usize, u32)>>` on `ExplorerCommand` keyed on the `IShellItemArray` pointer for `GetState`; return `E_NOTIMPL` from `EnumSubCommands` for children. Allocate all `PWSTR` return values with `CoTaskMemAlloc` and a NUL terminator.

- [ ] **Step 4: Run the tests to verify they pass**

Run: pinned-prefix `cargo test -p bic-win-shell`.
Expected: all tests pass; no `bic-*` crate appears in the runtime dependency tree. Export-symbol verification is the Task 5 PS test; defer to it rather than substituting a build-only check.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-win-shell
git commit -m "feat(m3b): implement COM factory and explorer command tree"
```

---

### Task 4: Path collection, request writing, and process spawn

**Files:**
- Create: `crates/bic-win-shell/src/paths.rs`, `crates/bic-win-shell/src/spawn.rs`
- Modify: `crates/bic-win-shell/src/command.rs` (`Invoke`), `crates/bic-win-shell/src/lib.rs`
- Test: `#[cfg(test)]` modules in `paths.rs` and `spawn.rs`, plus `command.rs`

**Interfaces:**
- Consumes: `RequestSpec`/`render` (Task 2), `ExplorerCommand` (Task 3).
- Produces: `pub fn collect_paths(items: &IShellItemArray) -> windows::core::Result<Vec<PathBuf>>`; `pub fn write_request(dir: &Path, spec: &RequestSpec) -> std::io::Result<PathBuf>`; `pub fn spawn_gui(exe: &Path, request: &Path, breakaway: bool) -> windows::core::Result<()>`; `pub fn should_retry_without_breakaway(err: &windows::core::Error) -> bool` (true only for Win32 error 5). `Invoke` calls collect → render → write → spawn(true), retrying `spawn(false)` on that error.

- [ ] **Step 1: Write the failing tests**

`collect_paths_unicode_and_spaces`: build a real `IShellItemArray` with `SHCreateShellItemArrayFromIDLists` from two temp files whose names contain a space and `🚀`; assert both paths are returned. Add a second test where `SIGDN_FILESYSPATH` fails for one item and assert the parsing fallback still yields that path (inject via a test-only helper taking a closure that returns the two display names). `write_request_writes_utf8_json`: assert the file exists, contains `"origin":"win-shell"`, and has a unique name across two calls. `retry_decision`: error code 5 → `true`, any other code → `false`. `invoke_with_500_paths_writes_one_request`: build 500 paths, call `Invoke` once, assert exactly one request file with 500 entries and that the constructed command line contains `--request` and no raw paths.

- [ ] **Step 2: Run the tests to verify they fail**

Run: pinned-prefix `cargo test -p bic-win-shell`
Expected: FAIL — path/spawn modules do not exist.

- [ ] **Step 3: Implement path collection, request writing, and spawn**

`GetDisplayName(SIGDN_FILESYSPATH)` first, `SIGDN_DESKTOPABSOLUTEPARSING` on failure; skip unusable items. Unique request filename: `bic-<pid>-<GUID>.json` under `std::env::temp_dir()`. `spawn_gui` uses `CreateProcessW` with `lpApplicationName = exe` and a quoted `--request <file>` command line; `CREATE_BREAKAWAY_FROM_JOB` only when `breakaway` is true; never `CREATE_NO_WINDOW`; never wait. Locate `bic-gui.exe` next to the DLL via `GetModuleFileNameW`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: pinned-prefix `cargo test -p bic-win-shell`
Expected: all tests pass, including the 500-path case; no test launches a real GUI window (use a nonexistent exe in the spawn test).

- [ ] **Step 5: Commit**

```bash
git add crates/bic-win-shell
git commit -m "feat(m3b): collect paths and launch GUI through request JSON"
```

---

### Task 5: Sparse manifest template, stamping, and GUI identity resource

**Files:**
- Create: `integrations/windows/AppxManifest.xml.template`, `integrations/windows/app.manifest`, `integrations/windows/assets/storelogo.png`, `Square150x150Logo.png`, `Square44x44Logo.png`, `integrations/windows/tests/manifest.test.ps1`, `integrations/windows/tests/exports.test.ps1`
- Modify: `xtask/src/main.rs`, `crates/bic-gui/build.rs`
- Test: `xtask` unit tests; the two new PS 5.1 tests; existing `integrations/windows/tests/icon.test.ps1`

**Interfaces:**
- Consumes: dev/release CLSIDs and token values from the spec; `CN=Ronggo`.
- Produces: `cargo xtask stamp-manifest --mode dev|release --out <path> [--publisher <subject>]` writing a fully substituted manifest; `BIC_APP_MANIFEST` env override for the GUI build's identity manifest; `integrations/windows/tests/manifest.test.ps1` and `exports.test.ps1` (both PS 5.1, exit 0 on pass).

- [ ] **Step 1: Write the failing tests**

`xtask` unit test `stamped_manifest_has_no_tokens`: stamp the template with dev values into a temp path, assert no `@...@` remains and that CLSID, DLL name, publisher, and `Verb Id="bicRoot"` match the spec table exactly. PS test `manifest.test.ps1`: run `cargo xtask stamp-manifest --mode dev` through the pinned-prefix command, then assert `uap10:AllowExternalContent=true`, both `rescap` capabilities (`sparse_capabilities_present`), `TrustLevel=mediumIL`, `RuntimeBehavior=win32App`, `AppListEntry=none`, `desktop4:Extension` → `desktop4:FileExplorerContextMenus` → `desktop5:ItemType Type="*"` → `desktop5:Verb Clsid`, and `com:SurrogateServer` → `com:Class` with `ThreadingModel="STA"`. Add `msix_metadata_matches_identity`: parse `app.manifest` and assert `publisher`, `packageName`, `applicationId` equal the stamped identity values. PS test `exports.test.ps1`: parse the release DLL's PE export directory and require `DllGetClassObject` and `DllCanUnloadNow` (no `dumpbin` dependency). Run both PS tests before implementation and confirm failure.

- [ ] **Step 2: Run the tests to verify they fail**

Run: pinned-prefix `cargo test -p xtask`; `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\manifest.test.ps1`; same for `exports.test.ps1`.
Expected: FAIL — template/command/DLL artifacts are absent.

- [ ] **Step 3: Implement the template, stamping, and identity resource**

Copy the manifest skeleton from spec §5 verbatim, with tokens from its token table. Add a `stamp-manifest` arm to `xtask`'s `main` dispatch and strict argument parser (errors on unknown flags, exit 2). Generate three minimal valid PNG assets. In `crates/bic-gui/build.rs`, add a Windows-only branch that compiles an `identity.rc` resource (`1 24 "app.manifest"`) using the same `windres` lookup as resource 101, honoring `BIC_APP_MANIFEST`; keep resource 101 untouched and emit `cargo:rerun-if-changed` for both resource inputs.

- [ ] **Step 4: Run the tests to verify they pass**

Run: pinned-prefix `cargo test -p xtask`; both PS tests; existing `icon.test.ps1`; pinned-prefix `cargo build --release -p bic-gui -p bic-win-shell`.
Expected: all exit 0; resource 101 still resolves; the stamped manifest has zero tokens.

- [ ] **Step 5: Commit**

```bash
git add integrations/windows xtask/src/main.rs crates/bic-gui/build.rs
git commit -m "feat(m3b): stamp sparse manifest and embed GUI package identity"
```

---

### Task 6: Signing, registration, and Inno Setup packaging

**Files:**
- Create: `integrations/windows/sign.ps1`, `integrations/windows/register-sparse.ps1`, `integrations/windows/unregister-sparse.ps1`, `integrations/windows/installer/setup.iss`, `integrations/windows/tests/package.test.ps1`
- Modify: `integrations/windows/README.md`
- Test: `integrations/windows/tests/package.test.ps1`

**Interfaces:**
- Consumes: stamped `.msix` and manifest from Task 5; M3a `register.ps1`/`unregister.ps1`.
- Produces: `sign.ps1 -Mode dev|release [-PfxPath PATH]` (password via env var only), `register-sparse.ps1 -Manifest <file> -ExternalLocation <dir> [-Preview]`, `unregister-sparse.ps1 -PackageName BuiltInCompress [-Preview]`, `installer/setup.iss`.

- [ ] **Step 1: Write the failing tests**

`package.test.ps1` (PS 5.1): parse every new `.ps1` with `[System.Management.Automation.Language.Parser]::ParseFile` and assert zero parse errors; assert `sign.ps1` contains the certificate-subject/match check and never logs the password env var; invoke both registration scripts with `-Preview` in a temp directory and assert they emit the exact `Add-AppxPackage -Path … -ExternalLocation …` / `Remove-AppxPackage` commands and perform no live calls; assert `setup.iss` contains the M3a `unregister.ps1` invocation and does not copy or modify source files. Run before implementation and confirm failure.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\package.test.ps1`
Expected: FAIL — scripts do not exist.

- [ ] **Step 3: Implement the scripts and installer**

`sign.ps1` dev mode creates a self-signed `CN=Ronggo` cert if absent, packs with `MakeAppx pack /o /nv`, signs with `SignTool sign /fd SHA256 /a`, exports the `.cer` into `Cert:\CurrentUser\TrustedPeople`; release mode reads the password from an env var, asserts cert Subject == manifest Publisher, and prints no secret. Registration scripts use preview mode for offline tests and cmdlet calls only when preview is absent. `setup.iss` installs the three binaries/assets/scripts to one directory, runs elevated M3a unregistration and sparse registration, and reverses both on uninstall. `README.md` documents the Explorer restart and `taskkill /f /im dllhost.exe` recovery and SDK/Inno prerequisites (R13).

- [ ] **Step 4: Run the tests to verify they pass**

Run: `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\package.test.ps1`; pinned-prefix `cargo test --workspace`; `cargo fmt --all -- --check`.
Expected: all exit 0; no elevated or live registry operation occurred.

- [ ] **Step 5: Commit**

```bash
git add integrations/windows
git commit -m "feat(m3b): add dev signing, sparse registration, and Inno Setup installer"
```

---

### Task 7: Timing evidence, A/B cold-start, VM checklist, and preserved ledger

**Files:**
- Create: `crates/bic-win-shell/examples/invoke_bench.rs`, `docs/superpowers/2026-11-26-m3b-invoke-bench.md`, `docs/superpowers/2026-11-26-m3b-cold-start-check.md`, `docs/superpowers/2026-11-26-m3b-vm-checklist.md`, `docs/superpowers/2026-11-26-m3b-sdd-ledger.md`
- Modify: `crates/bic-win-shell/Cargo.toml` (example target if needed)

**Interfaces:**
- Consumes: `Invoke`/`collect_paths` (Task 4), existing `cargo xtask bench-cold-start`, all rulings in the spec.
- Produces: `cargo run -p bic-win-shell --example invoke_bench --release --features win-shell` writing the invoke benchmark doc; A/B doc with control vs M3b deltas; VM checklist with explicit M3a supersession; preserved ledger.

- [ ] **Step 1: Write the failing tests / harness**

Create `invoke_bench.rs`: build a real `IShellItemArray` with 500 temp paths, call `Invoke` 100 times, measure with `Instant`, compute nearest-rank p50/p95, write the report to `docs/superpowers/2026-11-26-m3b-invoke-bench.md`. Add an assertion that every call returns `S_OK`. Create the VM checklist with the spec's supersession map and all runtime-only items; create the ledger scaffold with R1–R13 and cost-if-wrong columns. Run the example before implementation and confirm it cannot compile yet.

- [ ] **Step 2: Run to verify it fails**

Run: pinned-prefix `cargo run -p bic-win-shell --example invoke_bench --release --features win-shell`
Expected: FAIL — harness absent or failing assertion.

- [ ] **Step 3: Implement the harness and record evidence**

Finish the example, run it, record p50/p95 and whether the < 5 ms target holds; if p50 ≥ 5 ms, record the number and escalate in the ledger rather than silently changing the contract. Run the same-session A/B: pinned-prefix `cargo xtask bench-cold-start --launches 50 --binary <control main bic-gui.exe>` then the M3b binary, restoring `docs/superpowers/2026-11-25-m1-cold-start-bench.md` with `git checkout --` after each run; write deltas to the A/B doc. Do not compare against the stale 29.534 ms M1 baseline.

- [ ] **Step 4: Run the final gates to verify they pass**

Run: pinned-prefix `cargo test --workspace`; `cargo fmt --all -- --check`; `cargo check -p bic-core --target wasm32-unknown-unknown`; both PS tests from Tasks 5 and 6; pinned-prefix `cargo build --release --workspace`. Verify `git status --porcelain` shows no modification to the M1 bench doc and no live registry changes.

- [ ] **Step 5: Commit and hand off**

```bash
git add crates/bic-win-shell docs/superpowers
git commit -m "docs(m3b): record invoke timing, A/B cold start, VM checklist, and ledger"
```

Report the clean-VM items as unexecuted. Do not push, open a PR, or merge.
