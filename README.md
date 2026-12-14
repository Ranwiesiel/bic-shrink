# bic-shrink

**Built-in Compress** is an offline compressor for PDFs and images that lives in your
file manager's right-click menu. It shrinks a file to a hard upload limit — 500 KB,
1 MB, 2 MB, or a size you choose — without sending it anywhere.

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

A standalone presentation page with an interactive, in-browser compression demo lives at
[`docs/index.html`](docs/index.html). Open the file directly in a browser, or serve `docs/`
with `python3 -m http.server`. The page makes no network requests. It is also the entry point
for the repository's GitHub Pages site when Pages is enabled from the `docs/` folder.

Captured product media will be added here. Drop the assets into `docs/assets/`:

| Asset | Shows |
|---|---|
| `docs/assets/context-menu.png` | Windows context menu with the Compress submenu |
| `docs/assets/launcher.gif` | DMS launcher: `!shrink 500k <path>` to a finished toast |
| `docs/assets/drag-drop.gif` | Dragging a file onto the DMS bar pill |

To capture them on a Linux device with DMS running:

```bash
mkdir -p docs/assets
```

- **Launcher:** open the shell, type the query below, and record the toast:

  ```text
  !shrink 500k ~/Downloads/scan.pdf
  ```

- **Drag-and-drop:** record the bar pill while dropping a PDF onto it.
- **Context menu:** right-click a PDF in Dolphin or Nautilus, expand the submenu,
  and take a screenshot.

## Highlights

- Compresses PDFs and JPEG / PNG / WebP images to a target size.
- Searches for the highest quality that fits, with a small safety headroom.
- Keeps PDF pages and selectable text intact; never converts formats.
- Auto-detects document vs photo content, with a manual override.
- Reports honestly when a target is unreachable, including the closest achievable size.
- Warns before touching signed PDFs or animated WebP files; refuses encrypted PDFs.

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

MIT OR Apache-2.0. See `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE` and
`THIRD-PARTY-NOTICES.txt`.
