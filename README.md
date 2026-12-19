<div align="center">

# Built-in Compress (bic-shrink)

**Offline PDF and image compression, right in your file manager.**

Right-click a file, choose **500 KB**, **1 MB**, **2 MB**, or a custom target, and get a smaller copy beside the original — without uploading anything.

**[Download for Windows](https://github.com/Ranwiesiel/bic-shrink/releases/latest)** · **[Website & live image demo](https://ranwiesiel.github.io/bic-shrink/)** · **[Arch Linux install](#arch-linux)** · **[Changelog](CHANGELOG.md)**

[![License: MIT](https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square)](LICENSE)
[![Windows 11](https://img.shields.io/badge/Windows-11_x64-0078D4?style=flat-square)](#requirements)
[![Linux](https://img.shields.io/badge/Linux-Arch-FF9E1B?style=flat-square)](#requirements)
[![Offline](https://img.shields.io/badge/network-none-0b7f73?style=flat-square)](#highlights)
[![CI](https://github.com/Ranwiesiel/bic-shrink/actions/workflows/ci.yml/badge.svg)](https://github.com/Ranwiesiel/bic-shrink/actions/workflows/ci.yml)

<br>

<img src="docs/assets/demo-preview.gif" alt="Animated preview: right-click, choose a target size, and compress a JPG" width="640">

</div>

Built for upload limits, email attachments, scanned documents, and application portals that reject a file for being a few hundred kilobytes too large. Supported inputs are **PDF, JPEG, PNG, and WebP**.

Everything happens on your machine. There is no account, no upload, and no network
code in the shipped product. It searches for the highest quality that fits the target,
keeps PDF pages and selectable text intact, and reports the closest achievable size
when a target cannot be met. Inputs are never overwritten: the result is a new
`-compressed` file beside the original.

**Fast, because it is local.** Measured with the release CLI on the reference Windows
host: a 72 KB screenshot reaches 50 KB in about 0.27 s, and a 2.5 MB scanned PDF reaches
500 KB in about 1.2 s. Time scales with source size and target; no upload or network
round-trip is involved.

| Screenshot | Shows |
|---|---|
| ![Windows context menu with the Compress to submenu](docs/assets/right_click.png) | Right-click a file → **Built-in Compress → To 500 KB / 1 MB / 2 MB / Custom…** |
| ![Custom target window](docs/assets/GUI_Windows.png) | The Custom window: target size, unit, policy, and the compress button |

## Highlights

<table>
<tr>
<td width="50%" valign="top"><b>Right where you work.</b> Windows right-click menu; on Linux, DMS, Dolphin and Nautilus.</td>
<td width="50%" valign="top"><b>Hard targets.</b> 500 KB, 1 MB, 2 MB, or any size you type in.</td>
</tr>
<tr>
<td valign="top"><b>Honest search.</b> Highest quality that fits, with a small headroom. If a target is unreachable, you get the closest achievable size.</td>
<td valign="top"><b>Documents stay documents.</b> PDF pages and selectable text are kept intact; formats are never converted.</td>
</tr>
<tr>
<td valign="top"><b>Content-aware.</b> Detects document vs photo, with a manual override when it guesses wrong.</td>
<td valign="top"><b>Safe by default.</b> Warns on signed PDFs and animated WebP; refuses encrypted PDFs.</td>
</tr>
</table>

## Requirements

| Platform | What you need |
|---|---|
| Windows 11 (x64) | `BuiltInCompress-setup-<version>.exe` (administrator token for install) |
| Arch Linux | `makepkg -si` from `packaging/arch/PKGBUILD`, or the packaged tarball; DMS 2.1.2 / Dolphin / Nautilus as desired |

## Install

### Windows

1. Download `BuiltInCompress-setup-<version>.exe` from the [latest release](https://github.com/Ranwiesiel/bic-shrink/releases/latest) and run it as administrator. The same release includes `SHA256SUMS` if you want to verify the download first.
2. Windows SmartScreen may warn because the installer is signed with a self-signed certificate. Choose **More info → Run anyway** only if you obtained the installer from this project's release.
3. The installer trusts the pinned publisher certificate automatically (no prompt); its thumbprint is `834A05506F3367EBA20B3096AD9DA5DB6374CA58`.
4. The installer imports that pinned certificate into `LocalMachine\TrustedPeople` (and nowhere else), registers the signed sparse package for the installing account, and restarts Explorer once so the top-level menu appears. Open File Explorer windows close during that restart.
5. Uninstall from **Settings → Apps → Installed apps** (or Add/Remove Programs). Uninstall removes the package, the legacy registry keys, the pinned certificate from `LocalMachine\TrustedPeople` / `CurrentUser\TrustedPeople`, and the `HKLM\SOFTWARE\BuiltInCompress` record. It intentionally keeps `%APPDATA%\BuiltInCompress\config.toml` so your custom target survives a reinstall.

### Arch Linux

```bash
cd packaging/arch
makepkg -si
```

This builds the split packages `built-in-compress` and `built-in-compress-nautilus` (`pkgver=1.0.0`). After installing, run `bic-shrink-setup` as your user to copy the DMS plugin payload into `$XDG_CONFIG_HOME/dms/plugins/bicShrink` and register the Open With / Dolphin / Nautilus entries:

```bash
bic-shrink-setup
```

Then, in DMS, open **Settings → Plugins → Scan for Plugins**, enable **Built-in Compress**,
and reload with `dms ipc call plugins reload bicShrink`. The setup also registers a
Dolphin/KIO service menu and (with `nautilus-python`) a Nautilus extension; restart
Nautilus with `nautilus -q` to load the extension. Full details live in
`integrations/dms/bic-shrink/README.md`.

### From source

```bash
# Linux / from-source CLI + DMS integration
cargo install --path crates/bic-cli          # installs `bic` on PATH
bash integrations/dms/bic-shrink/install.sh
```

For the Windows developer build/sign/install flow, see `integrations/windows/README.md`.

## Usage

### Context menu and gestures

Right-click a supported file and choose **Built-in Compress → To 500 KB / 1 MB /
2 MB / Custom…**. On Linux the same three presets appear in DMS's Open With, Dolphin's
service menu and Nautilus's submenu. You can also drag files onto the DMS bar pill or
click the pill to use the file picker.

### DMS launcher

```text
!shrink /home/me/scan.pdf            # choose a preset
!shrink 500k /home/me/scan.pdf       # compress immediately
!shrink 1,5m ~/Downloads/photo.jpg
!shrink continue                     # confirm a warned file
```

Targets accept `500k`, `1,5 MB`, `2mb` or a raw byte count. Paths must be absolute or
start with `~`; spaces and Unicode are preserved and no shell expansion is performed.

### CLI

```bash
bic compress --target 500k -- ./transcript.pdf
bic compress --target 1mb --policy document -- ./scan1.png ./scan2.png
bic compress --target 2mb --json -- ./report.pdf > report.json
bic probe --json -- ./report.pdf       # pre-flight metadata
bic merge --target 2mb -- ./page1.png ./page2.png
```

`--target` accepts `500k`, `500 KB`, `1,5 MB`, `2mb` or a byte count. Output goes beside
each input as `<name>-compressed.ext` (then `-2`, `-3`, …), or to `--out-dir DIR`.

Exit codes: `0` all reached · `1` mixed batch · `2` usage/schema error · `3` hard failure
· `4` nothing produced because targets were unreachable.

### GUI

```bash
bic-gui --preset 500k -- ./transcript.pdf   # compact progress window
bic-gui ./transcript.pdf                    # full Custom window
bic-gui --request request.json              # shell integration path
```

The `--request` file is the frozen machine-readable contract (`schema: 1`):

```json
{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["/home/me/transcript.pdf"],
  "origin": "direct"
}
```

`origin` is one of `win-shell`, `nautilus`, `direct`, `cli`. An optional
`show_custom_ui` field (default `false`) opens the full Custom window.

### Pre-flight warnings

Before compressing, the shell integrations run `bic probe --json -- <path>`:

- **Encrypted** PDFs are a hard stop — no output is written.
- **Signed** PDFs and **animated** WebP files need a confirmation click first.
- A clean probe goes straight to compression.

## Known limitations

- **Self-signed publisher.** The Windows installer is signed with a self-signed certificate (`CN=Ronggo`, thumbprint `834A05506F3367EBA20B3096AD9DA5DB6374CA58`). SmartScreen may warn; the installer trusts only that pinned certificate, and only in `LocalMachine\TrustedPeople`.
- **Per-account menu.** The Windows sparse-package menu is registered for the installing user account only. Other accounts on the same machine can run the registration step for their own account; machine-wide provisioning (`Add-AppxProvisionedPackage`) is out of scope for 1.0.
- **x64 only.** Windows and Arch packaging target x64. ARM64 is not shipped in 1.0.
- **Ghostscript sandbox.** PDF tier 2 runs Ghostscript with `-dSAFER`, null stdio, private temp files, and a 120 s timeout, but there is no OS job-object sandbox. Treat untrusted PDFs accordingly.
- **No video/audio.** Video and audio compression are out of scope for 1.0.
- **Config kept on uninstall.** `%APPDATA%\BuiltInCompress\config.toml` is intentionally left behind so a reinstall keeps your custom target.

## Architecture

```mermaid
flowchart LR
    S[Context menu · DMS launcher/widget/daemon<br/>Dolphin · Nautilus] --> F[bic-gui.exe or bic CLI]
    F --> I[bic-ipc<br/>schema 1 request + report]
    I --> C[bic-core]
    C --> C1[search: converge]
    C --> C2[image: JPEG · PNG · WebP]
    C --> C3[PDF tiers 0/1/2 + merge]
    C --> C4[policy: document vs photo]
    C1 --> O[<name>-compressed.ext]
    C2 --> O
    C3 --> O
    C4 --> C1
```

The shell integrations are thin: they build a request, launch a binary and render a
report. All compression lives in `bic-core`, which is platform-neutral — it has no
subprocesses, OS threads or platform branches, and is checked against
`wasm32-unknown-unknown` as an enforceable purity gate. That is why the Windows GUI can
call the engine in-process and the Linux plugin can call the same engine through `bic`.

### Inside the code

| Crate / directory | Purpose |
|---|---|
| `crates/bic-core` | Engine: size search, encoders, PDF tiers, policy, probe, report |
| `crates/bic-cli` | Headless `bic` command (`compress`, `merge`, `probe`) |
| `crates/bic-gui` | Slint GUI, progress, cancellation, drag-and-drop, request handling |
| `crates/bic-ipc` | Frozen request/report types shared by binaries and shells |
| `crates/bic-win-shell` | Windows COM shell extension (legacy verbs + modern menu) |
| `integrations/windows` | Manifest, signing, registration, installer, offline tests |
| `integrations/dms/bic-shrink` | DMS plugin: launcher, widget, daemon, Open With, Dolphin, Nautilus |
| `xtask` | Manifest stamping and cold-start harness |
| `corpus` | Test fixtures; never shipped |
| `docs/superpowers` | Specs, plans, ledgers, VM checklists and benchmark evidence |

## Verification

```bash
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p bic-core --target wasm32-unknown-unknown
python integrations/dms/bic-shrink/tests/check_manifest.py
python -m unittest discover -s integrations/dms/bic-shrink/tests -p 'test_*.py'
python packaging/arch/tests/test_pkgbuild.py
```

The suite covers the engine, CLI, request/report contract, shell payloads, the Linux
integration, and the Arch packaging layout.

## Status

| Area | Status |
|---|---|
| Engine, CLI and GUI | 1.0.0 |
| Windows context menus (sparse package + legacy fallback) | 1.0.0 (x64) |
| Linux (DMS, Dolphin, Nautilus, Arch packaging) | 1.0.0 (x64) |
| Video and audio | Out of scope |
| ARM64 | Out of scope |

## Design documents

- Core product: `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`
- GUI: `docs/superpowers/specs/2026-11-25-m1-gui-design.md`
- Windows legacy menu: `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md`
- Windows modern menu: `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md`
- DMS launcher: `docs/superpowers/specs/2026-11-25-dms-launcher-plugin-design.md`
- DMS zero-typing: `docs/superpowers/specs/2026-11-25-dms-zero-typing-design.md`
- Context menus: `docs/superpowers/specs/2026-11-25-dolphin-context-menu-design.md`
- v1.0 release: `docs/superpowers/specs/2026-12-14-v1.0-release-design.md`

## Licence

The project code is MIT-licensed. See `LICENSE`. Binary distributions also include third-party components under their own licences, most notably Slint (GPL-3.0-only or Slint's commercial licences) and the embedded Noto Sans font (SIL Open Font License 1.1); see `THIRD-PARTY-NOTICES.txt`.
