# Built-in Compress

Offline-first file compression for the operating system's right-click menu: get a PDF
or image under a hard upload limit (500 KB / 1 MB / 2 MB) without uploading it anywhere.

A 12 MB scanned transcript becomes a ~480 KB `transcript-compressed.pdf` beside the
original, with text still selectable and the page count unchanged.

## Status

| Milestone | Scope | Status |
|---|---|---|
| M0 | `bic-core` engine + CLI + fixture corpus | Complete |
| M1 | Slint GUI, progress, cancel, drag-and-drop, cold-start bench | Complete; p50 29.534 ms baseline |
| M2 | Nautilus shim + Arch packaging | Linux track, separate work |
| M3a | Legacy Windows registry context menu | Complete (merged PR #4) |
| M3b | Sparse package + COM modern top-level menu + signing + installer | Complete in code (merged PR #5); **clean-Win11 VM acceptance still outstanding** |
| M4 | Video/audio | Not started |

No network code ships in the product. Compression is local and offline.

## Quick start

### CLI

```powershell
bic compress --target 500k -- .\transcript.pdf
bic compress --target 1mb --policy document -- .\scan1.png .\scan2.png
bic compress --target 2mb --json -- .\report.pdf > report.json
```

`--target` accepts `500k`, `500 KB`, `1,5 MB`, `2mb`, or a byte count. Output is written
beside each input as `<name>-compressed.ext` (then `-2`, `-3`, …); inputs are never
overwritten. Use `--out-dir` to redirect output.

Exit codes: `0` all reached · `1` mixed batch · `2` usage/schema error · `3` hard failure
· `4` nothing produced because targets were unreachable at acceptable quality.

### GUI

```powershell
bic-gui --preset 500k -- .\transcript.pdf     # compact progress window
bic-gui .\transcript.pdf                       # full Custom window
bic-gui --request request.json                 # shell integration path
```

The `--request` file is the frozen machine-readable contract (`schema: 1`):

```json
{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["C:\\Users\\me\\transcript.pdf"],
  "origin": "win-shell"
}
```

`origin` is one of `win-shell`, `nautilus`, `direct`, `cli`. An optional additive
`show_custom_ui` field (default `false`) opens the full Custom window for a request.

### Windows context menu

- **M3a (legacy, "Show more options"):** `integrations/windows/register.ps1 -InstallDir <dir>`.
- **M3b (modern, top-level):** requires a signed sparse package. See
  `integrations/windows/README.md` for the dev loop, dev certificate (`CN=Ronggo`),
  Inno Setup installer, Explorer restart, and `dllhost.exe` recovery.

Installing M3b unregisters the legacy M3a verbs; uninstall reverses both. Registration
on the operator's development machine is never performed by the test scripts.

## Building

Toolchain: Rust `stable`, target `x86_64-pc-windows-gnu`. On this host every cargo
command is prefixed with:

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
cargo build --release --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo check -p bic-core --target wasm32-unknown-unknown
```

The `wasm32-unknown-unknown` check is an enforceable purity gate: `bic-core` must not
contain subprocesses, OS threads, or platform branches. Shell integrations stay thin
and never link the engine.

Windows packaging needs the Windows SDK (`MakeAppx.exe`, `SignTool.exe`), Inno Setup
(`iscc.exe`), and `windres.exe` (`C:\Strawberry\c\bin\windres.exe` on this host). These
tools are **not** installed on the development host, so no signed installer is produced
here.

## Repository layout

```
crates/bic-core/         compression engine (platform-neutral)
crates/bic-cli/          headless `bic` CLI
crates/bic-gui/          Slint GUI
crates/bic-ipc/          frozen request/report types
crates/bic-win-shell/    Windows-only COM cdylib (M3b)
integrations/windows/    manifest template, signing, registration, installer, tests
integrations/nautilus/   Linux track
packaging/arch/          Linux track
xtask/                   manifest stamping + cold-start bench
corpus/                  test fixtures (never shipped)
docs/superpowers/        specs, plans, ledgers, VM checklists, benchmark evidence
```

## Design and verification

- Binding design: `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`
- M3a: `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md`
- M3b: `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md`
- M3b ledger: `docs/superpowers/2026-11-26-m3b-sdd-ledger.md`
- VM acceptance: `docs/superpowers/2026-11-26-m3b-vm-checklist.md`
- Invoke timing: `docs/superpowers/2026-11-26-m3b-invoke-bench.md`
- Cold-start A/B: `docs/superpowers/2026-11-26-m3b-cold-start-check.md`

Offline verification covers registry/manifest payloads, COM exports, request-JSON
round-trips, 500-path single invocation, Unicode paths, and cold-start A/B. Runtime
menu presence, package identity, Defender/SmartScreen recognition, and output-beside-
source behaviour require a clean Windows 11 VM and are recorded as unexecuted gates.

Known limitations: `Invoke` p50 measured 10.897 ms against a < 5 ms target (escalated,
not retargeted); the release signing certificate is deferred; SmartScreen reputation
requires a public certificate; ARM64 packages are deferred.

## Licence

MIT OR Apache-2.0. See `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`, and
`THIRD-PARTY-NOTICES.txt`.
