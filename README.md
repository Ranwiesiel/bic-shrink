<div align="center">

# bic-shrink

**Built-in Compress** — offline PDF and image compression, right in your file manager.

[![License: MIT](https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square)](LICENSE)
[![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?style=flat-square)](#requirements)
[![Linux](https://img.shields.io/badge/Linux-DMS_2.1.2-FF9E1B?style=flat-square)](#requirements)
[![Offline](https://img.shields.io/badge/network-none-0b7f73?style=flat-square)](#highlights)

<br>

<a href="docs/assets/bic-shrink-demo.mp4"><img src="docs/assets/demo-poster.webp" alt="Built-in Compress demo: JPG 346 KB to 93,6 KB, PDF 100 MB to 37,7 MB, PNG 305 KB to 35,4 KB" width="960"></a>

<sub>▶ <a href="docs/assets/bic-shrink-demo.mp4">Watch the 64-second demo</a> · 720p MP4, 1.7 MB, silent</sub>

<br>

<img src="docs/assets/demo-preview.gif" alt="Animated preview: right-click, choose a target size, and compress a JPG" width="640">

</div>

Everything happens on your machine. There is no account, no upload, and no network
code in the shipped product. It searches for the highest quality that fits the target,
keeps PDF pages and selectable text intact, and reports the closest achievable size
when a target cannot be met. Inputs are never overwritten: the result is a new
`-compressed` file beside the original.

**Fast, because it is local.** Measured with the release CLI on the reference Windows
host: a 72 KB screenshot reaches 50 KB in about 0.27 s, and a 2.5 MB scanned PDF reaches
500 KB in about 1.2 s. Time scales with source size and target; no upload or network
round-trip is involved.

## Demo

The animation above covers the first 28 seconds. The [full clip](docs/assets/bic-shrink-demo.mp4)
adds a 100 MB PDF compressed to 37,7 MB and a PNG from 305 KB to 35,4 KB. Both the still
and the animation link to the MP4 — GitHub does not preview inline `<video>` tags.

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
| Windows 11 (x64) | `BuiltInCompress-setup.exe` |
| Linux | Dux Modular Shell 2.1.2, Dolphin or Nautilus, `bic` on `PATH`, and `python3` |

## Install

### Windows

Run `BuiltInCompress-setup.exe` as administrator to install the context menu.

### Linux

```bash
cargo install --path crates/bic-cli          # installs `bic` on PATH
bash integrations/dms/bic-shrink/install.sh
```

In DMS, open **Settings → Plugins → Scan for Plugins**, enable **Built-in Compress**,
and reload with `dms ipc call plugins reload bicShrink`. The installer also registers the
Open With entries, a Dolphin/KIO service menu, and (with `nautilus-python`) a Nautilus
extension; it prints the Nautilus restart hint. Full details live in
`integrations/dms/bic-shrink/README.md`.

## Usage

### Context menu and gestures

Right-click a supported file and choose **Compress with Built-in → To 500 KB / 1 MB /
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
cargo check -p bic-core --target wasm32-unknown-unknown
python integrations/dms/bic-shrink/tests/check_manifest.py
python -m unittest discover -s integrations/dms/bic-shrink/tests -p 'test_*.py'
```

The suite covers the engine, CLI, request/report contract, shell payloads and the Linux
integration.

## Status

| Area | Status |
|---|---|
| Engine, CLI and GUI | Complete |
| Windows context menus | Complete |
| Linux (DMS, Dolphin, Nautilus) | Complete |
| Video and audio | Not started |

## Design documents

- Core product: `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`
- GUI: `docs/superpowers/specs/2026-11-25-m1-gui-design.md`
- Windows legacy menu: `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md`
- Windows modern menu: `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md`
- DMS launcher: `docs/superpowers/specs/2026-11-25-dms-launcher-plugin-design.md`
- DMS zero-typing: `docs/superpowers/specs/2026-11-25-dms-zero-typing-design.md`
- Context menus: `docs/superpowers/specs/2026-11-25-dolphin-context-menu-design.md`

## Licence

MIT. See `LICENSE` and `THIRD-PARTY-NOTICES.txt`.
