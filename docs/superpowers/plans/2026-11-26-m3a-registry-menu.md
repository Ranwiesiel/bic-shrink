# M3a — Windows Legacy Registry Context Menu Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A static Win11 registry context menu that launches the existing `bic-gui` through the frozen argv contract, plus parameterized registration/unregistration scripts and offline verification.

**Architecture:** Integration-only. `bic-gui/build.rs` gains a Windows-only branch that compiles `integrations/windows/shell.rc` (icon ID 101) with `windres.exe` into an object linked into the exe. Two PowerShell 5.1 scripts write or remove registry entries; a `-RegFile` mode emits a UTF-16LE `.reg` payload for offline structural assertions, so no live registry is touched on this host. No crate, COM DLL, engine, schema or exit-code changes.

**Tech Stack:** Windows PowerShell 5.1 (`powershell.exe`), MinGW `windres.exe` (verified at `C:\Strawberry\c\bin\windres.exe`), Python 3.11 for one-time icon asset generation, Rust 1.100 / `stable-x86_64-pc-windows-gnu`, PS P/Invoke (`LoadLibraryEx`, `LoadImage`, `MAKEINTRESOURCE(101)`).

**Spec:** `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md` (authoritative for M3a) and `docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (binding authority).

## Global Constraints

- Branch `feat/m3a-registry-menu`; worktree `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3a-registry-menu`; BASE `b7b0b38` (149 workspace tests green, clean).
- **Every cargo command is prefixed with** `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`. Omitting either selects the wrong toolchain.
- Menu label is exactly `"Built-in Compress"` (O2 ruling). Four verb IDs in exact order: `Bic500kb;Bic1mb;Bic2mb;BicCustom`.
- CommandStore path is `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell` (R2 ruling). Shell verbs use `%1`, never `%*` (R5).
- Parent shell key is physically `HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress` (the machine view of `HKCR`).
- Frozen and untouched: `bic_ipc::Request`, `JobReport`, `SCHEMA`, exit codes 0/1/2/3/4, output naming, `bic-gui` argv forms, `bic-core`, `bic-cli`, `Cargo.lock`.
- No COM, no package identity, no signing, no `bic-win-shell` crate, no copying or modifying binaries. Registration writes registry entries only.
- Scripts are Windows PowerShell 5.1 compatible (no `pwsh`, no external modules). `.reg` files are UTF-16LE: `Set-Content -Encoding Unicode`.
- No elevated or live HKCR/HKLM writes on the operator's host. Offline tests use `-RegFile` only.
- `cargo test --workspace`, `cargo fmt --all -- --check` and `cargo check -p bic-core --target wasm32-unknown-unknown` stay green after every task.
- **Controller correction to spec §6:** icon resolution is validated with `LoadLibraryEx` + `LoadImage(MAKEINTRESOURCE(101))`, not `ExtractIconEx`, because `ExtractIconEx` can return a fallback icon when resource 101 is absent. Same intent, more reliable negative case.
- The controller maintains `docs/superpowers/2026-11-26-m3a-sdd-ledger.md` in the worktree as work proceeds; it is the preserved ledger at handoff.
- Branch is not pushed and no PR is opened without the operator's instruction.

## Review Focus

These are the inputs/failures the spec implies but a happy-path script read would miss. Each is pinned in its owning task.

1. **Install directory containing spaces and Unicode** — `.reg` must double backslashes and escape quotes without losing the Unicode characters. Task 2 test asserts exact strings for `D:\Bic 🚀`.
2. **Multi-select** — the shell appends each further path as a separate argv element; the stored command must anchor with `%1` and never quote all paths into one string. Task 2 test asserts all four exact command strings; the VM checklist exercises the live behavior.
3. **Unregistration after the binary was removed** — cleanup must not require `bic-gui.exe` to exist. Task 3 test runs `unregister.ps1` with a nonexistent install directory and still expects exact removal stubs.
4. **Missing icon resource must fail validation** — a fallback icon must not be mistaken for resource 101. Task 1 test uses `LoadImage` with `MAKEINTRESOURCE(101)`, which returns zero when absent.
5. **M1 bench evidence must not be clobbered** — `cargo xtask bench-cold-start` writes `docs/superpowers/2026-11-25-m1-cold-start-bench.md` unconditionally. Task 4 captures the printed p50/p95, restores that file with `git checkout --`, and records M3a numbers in a new document.

---

## File Structure

```
integrations/windows/
  assets/bic.ico                    one-time generated icon (16×16 + 32×32)
  shell.rc                          `101 ICON "assets/bic.ico"`
  register.ps1                      parameterized writer + -RegFile mode
  unregister.ps1                    exact inverse + -RegFile mode
  README.md                         install usage and limitations
  tests/registration.test.ps1       offline registry structural assertions
  tests/icon.test.ps1               resource-101 resolution assertion
crates/bic-gui/build.rs             + Windows-only windres branch
docs/superpowers/2026-11-26-m3a-cold-start-check.md   M3a bench record
docs/superpowers/2026-11-26-m3a-vm-checklist.md       runtime acceptance steps
docs/superpowers/2026-11-26-m3a-sdd-ledger.md         controller ledger
```

---

### Task 1: Icon asset, resource script and build-time embedding

**Files:**
- Create: `integrations/windows/assets/bic.ico`, `integrations/windows/shell.rc`, `integrations/windows/tests/icon.test.ps1`
- Modify: `crates/bic-gui/build.rs`

**Interfaces:**
- Consumes: existing `slint_build::compile_with_config` call in `build.rs`; `windres.exe` on PATH or `BIC_WINDRES`/`WINDRES`.
- Produces:
  - `101 ICON "assets/bic.ico"` as resource ID 101 in `bic-gui.exe`.
  - `powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/icon.test.ps1 -Binary <exe>` → exit 0 when resource 101 resolves, exit 1 otherwise.

- [ ] **Step 1: Write the failing test**

Create `integrations/windows/tests/icon.test.ps1` (PS 5.1). It accepts `-Binary <path>` (default `target\release\bic-gui.exe`), resolves the icon directory relative to the script, and does three checks:
  - the ICO file exists and `[System.Drawing.Icon]::new($path)` loads with width 32;
  - `LoadLibraryEx($Binary, [IntPtr]::Zero, 0x00000002)` returns a nonzero handle;
  - `LoadImage($handle, [IntPtr]101, 1, 0, 0, 0)` returns a nonzero handle, then `DestroyIcon` and `FreeLibrary`.
Each failed check writes a diagnostic and exits 1; all passing exits 0.

- [ ] **Step 2: Run it to verify it fails**

Build the current release binary first, then run the test:

```
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo build --release -p bic-gui
powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/icon.test.ps1 -Binary target\release\bic-gui.exe
```
Expected: nonzero exit at the ICO or resource check (both the asset and the `.rc` are absent).

- [ ] **Step 3: Create the icon asset and resource script**

Use Python 3.11 once to write `integrations/windows/assets/bic.ico`: a valid ICO directory with **two** 32-bpp BGRA entries, 16×16 and 32×32, containing an original simple glyph (stacked pages with a downward arrow). The generated file is committed; no Python dependency is introduced into the build. Create `integrations/windows/shell.rc` containing exactly:

```
101 ICON "assets/bic.ico"
```

- [ ] **Step 4: Add the Windows-only build branch**

In `crates/bic-gui/build.rs`, keep the Slint compile call unchanged and add: read `CARGO_CFG_TARGET_OS`; on non-Windows, do nothing. On Windows, locate `windres` in this order — `BIC_WINDRES`, `WINDRES`, `windres` on PATH, then common MinGW/Git-for-Windows `bin\windres.exe` locations — and fail with a message listing every attempted location if none exists. Run `<windres> -i ../../integrations/windows/shell.rc -o <OUT_DIR>/shell.o -O coff -F pe-x86-64`, then emit `cargo:rustc-link-arg=<OUT_DIR>/shell.o`, `cargo:rerun-if-changed` for `shell.rc` and `bic.ico`, and `cargo:rerun-if-env-changed=BIC_WINDRES`. (`-O coff` and `-F pe-x86-64` are verified against the installed tool.)

- [ ] **Step 5: Run to verify it passes**

Rebuild release and rerun the icon test. Expected: exit 0, and the ICO loads at 32×32 with resource 101 resolving from the exe. Then `cargo fmt --all -- --check`, `cargo test --workspace` (149 tests), and `cargo check -p bic-core --target wasm32-unknown-unknown` (exit 0).

- [ ] **Step 6: Commit**

`git add integrations/windows/assets integrations/windows/shell.rc integrations/windows/tests/icon.test.ps1 crates/bic-gui/build.rs && git commit -m "feat(m3a): embed icon resource 101 into bic-gui.exe"`

---

### Task 2: Registration script and exact registry payload assertions

**Files:**
- Create: `integrations/windows/register.ps1`, `integrations/windows/tests/registration.test.ps1`

**Interfaces:**
- Consumes: nothing from Task 1 (the scripts only format a path string).
- Produces:
  - `register.ps1 -InstallDir <path> [-RegFile <path>]` → with `-RegFile`, writes a UTF-16LE Windows Registry Editor 5.00 file and touches no registry; without it, writes the same keys via `New-Item`/`New-ItemProperty`. Requires `<InstallDir>\bic-gui.exe` to exist. Exit 0 on success, nonzero on validation failure.
  - `powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/registration.test.ps1` → exit 0 when all assertions pass.

- [ ] **Step 1: Write the failing test**

Create `tests/registration.test.ps1`. Set `$install = 'D:\Bic 🚀'` (Unicode and a space), call `register.ps1 -InstallDir $install -RegFile <tempfile>`, read the file with `Get-Content -Encoding Unicode -Raw`, and assert these exact substrings (and fail/throw otherwise):

```
[HKEY_LOCAL_MACHINE\SOFTWARE\Classes\*\shell\BuiltInCompress]
"MUIVerb"="Built-in Compress"
"Icon"="D:\\Bic 🚀\\bic-gui.exe,-101"
"SubCommands"="Bic500kb;Bic1mb;Bic2mb;BicCustom"
"MultiSelectModel"="Player"
"AppliesTo"="System.FileExtension:=.pdf OR System.FileExtension:=.jpg OR System.FileExtension:=.jpeg OR System.FileExtension:=.png OR System.FileExtension:=.webp"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic500kb]
@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 500k -- \"%1\""
@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 1m -- \"%1\""
@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 2m -- \"%1\""
@="\"D:\\Bic 🚀\\bic-gui.exe\" \"%1\""
```
Also assert exactly four child `MUIVerb` labels (`To 500 KB`, `To 1 MB`, `To 2 MB`, `Custom…`), that the `.reg` starts with `Windows Registry Editor Version 5.00`, and that it contains no `CLSID`, `Appx`, `DllGetClassObject`, `copy`, or `robocopy` text. The test must use a temp path under `[System.IO.Path]::GetTempPath()` and remove it in a `finally` block.

- [ ] **Step 2: Run it to verify it fails**

`powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/registration.test.ps1`
Expected: nonzero exit — the script file does not exist.

- [ ] **Step 3: Implement `register.ps1`**

Parameters: `[Parameter(Mandatory=$true)][string]$InstallDir`, `[string]$RegFile`. Join `$InstallDir` with `bic-gui.exe` and fail if it does not exist. Build an ordered list of registry entries for the parent and four children in §4 of the spec. Escape each path for `.reg` syntax by doubling `\` and prefixing `"` with `\`. When `$RegFile` is supplied, write all lines with `Set-Content -Encoding Unicode`; otherwise apply the same entries with `New-Item -Force`/`New-ItemProperty -Force` under the exact HKLM paths and write no other keys. Preserve the exact value order and strings asserted in Step 1.

- [ ] **Step 4: Run it to verify it passes**

Rerun the test. Expected: exit 0 with no assertion output. Then run `cargo test --workspace` (149 tests), `cargo fmt --all -- --check`, and `cargo check -p bic-core --target wasm32-unknown-unknown`.

- [ ] **Step 5: Commit**

`git add integrations/windows/register.ps1 integrations/windows/tests/registration.test.ps1 && git commit -m "feat(m3a): registry registration script with offline payload test"`

---

### Task 3: Unregistration script and residue assertions

**Files:**
- Create: `integrations/windows/unregister.ps1`
- Modify: `integrations/windows/tests/registration.test.ps1`

**Interfaces:**
- Consumes: the exact key paths from Task 2's produced payload.
- Produces:
  - `unregister.ps1 -InstallDir <path> [-RegFile <path>]` → removal-only payload or registry deletion for exactly the five M3a keys. `-InstallDir` is required for symmetry but the binary's existence is **not** checked.
  - The extended `registration.test.ps1` exit code covers registration and unregistration.

- [ ] **Step 1: Extend the failing test**

Append to `tests/registration.test.ps1`: call `unregister.ps1 -InstallDir 'D:\already-uninstalled' -RegFile <tempfile>` (a path where `bic-gui.exe` does not exist), read with `-Encoding Unicode -Raw`, and assert exactly these five removal stubs and no other key headers:

```
[-HKEY_LOCAL_MACHINE\SOFTWARE\Classes\*\shell\BuiltInCompress]
[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic500kb]
[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic1mb]
[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic2mb]
[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\BicCustom]
```
Assert the count of lines beginning with `[` is exactly 5 (the five removal stubs; the `Windows Registry Editor Version 5.00` header does not start with `[`) and that no line begins with `[HKEY` (i.e. no re-addition).

- [ ] **Step 2: Run it to verify it fails**

Rerun the test. Expected: nonzero exit — `unregister.ps1` does not exist.

- [ ] **Step 3: Implement `unregister.ps1`**

Parameters match Task 2. Do not check for `bic-gui.exe`. When `-RegFile` is supplied, write the header plus the five `[-HKEY...]` lines in UTF-16LE. Otherwise call `Remove-Item -Recurse -Force` on exactly those five registry keys, ignoring only "path not found" errors and rethrowing others. Never delete a sibling or parent key beyond `BuiltInCompress` itself.

- [ ] **Step 4: Run it to verify it passes**

Rerun `registration.test.ps1`. Expected: exit 0 covering both blocks. Then `cargo test --workspace` (149 tests), `cargo fmt --all -- --check`, wasm gate exit 0.

- [ ] **Step 5: Commit**

`git add integrations/windows/unregister.ps1 integrations/windows/tests/registration.test.ps1 && git commit -m "feat(m3a): registry unregistration with residue assertions"`

---

### Task 4: Usage docs, VM checklist and the final verification gate

**Files:**
- Create: `integrations/windows/README.md`, `docs/superpowers/2026-11-26-m3a-vm-checklist.md`, `docs/superpowers/2026-11-26-m3a-cold-start-check.md`
- No source changes.

**Interfaces:**
- Consumes: the scripts and tests from Tasks 1–3; the release `bic-gui.exe` from Task 1.

- [ ] **Step 1: Write the documentation**

`integrations/windows/README.md`: exact commands for `register.ps1`/`unregister.ps1` with `-InstallDir`, the `-RegFile` offline mode, the administrator-token requirement for machine scope, Explorer restart after registration changes, the `BIC_WINDRES` override, and the M3a non-goals (no COM, no package, no signing). `docs/superpowers/2026-11-26-m3a-vm-checklist.md`: the runtime acceptance steps from spec §8 — clean Win11 VM; elevated register; Explorer restart; menu on the five supported extensions; absent on `.zip`; four verbs with icon; multi-select all files in one invocation; preset output plus compact skeleton; Custom full GUI; spaces/Unicode paths; large-selection probe against the 32,767-character limit and 100-item `Player` cap; unregistration residue check. Leave each step as an unchecked item for the operator to execute.

- [ ] **Step 2: Run the final offline gate**

```
powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/registration.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File integrations/windows/tests/icon.test.ps1 -Binary target\release\bic-gui.exe
cargo test --workspace
cargo fmt --all -- --check
cargo check -p bic-core --target wasm32-unknown-unknown
```
Expected: all exit 0; 149 workspace tests. No registry writes occur.

- [ ] **Step 3: Check cold-start without clobbering M1 evidence**

Run the bench, capture its printed p50/p95, then **immediately** restore the file it rewrites:

```
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask bench-cold-start --launches 50 --binary target\release\bic-gui.exe
git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md
git status --porcelain
```
`git status` must not list the M1 bench doc. Write the captured p50/p95, run date and the 29.534 ms M1 baseline into `docs/superpowers/2026-11-26-m3a-cold-start-check.md`. A p50 over 150 ms or >10% above baseline stops the milestone for investigation; otherwise record "no regression" and continue.

- [ ] **Step 4: Commit**

`git add integrations/windows/README.md docs/superpowers/2026-11-26-m3a-vm-checklist.md docs/superpowers/2026-11-26-m3a-cold-start-check.md && git commit -m "docs(m3a): install usage, VM acceptance checklist and cold-start record"`

- [ ] **Step 5: Controller handoff (not an implementer step)**

Update `docs/superpowers/2026-11-26-m3a-sdd-ledger.md` with the dispatch log, rulings, review verdicts and the explicit list of VM-only checks. Do not push the branch or open a PR without the operator's instruction.

---

## Completion Checklist

- [ ] Icon resource 101 resolves from the release `bic-gui.exe`; `.ico` loads at 32×32.
- [ ] Offline tests assert exact parent values, four child command strings with `%1`, Unicode/space escaping, and residue-free unregistration.
- [ ] 149 workspace tests green; fmt clean; wasm gate exit 0.
- [ ] Cold-start p50 recorded without modifying M1 evidence; no regression.
- [ ] VM checklist and preserved ledger committed; branch not pushed; no PR opened.
