# Built-in Compress for Dux Shell

A local-only [Dux Modular Shell](https://duxlabs.dev) launcher plugin that compresses
a PDF or image to a target upload limit with the `bic` CLI. Nothing leaves the
machine and the plugin requests no `network` permission.

## Install

Two steps, from this repository:

```bash
cargo install --path crates/bic-cli
bash integrations/dms/bic-shrink/install.sh
```

The script copies the plugin to `${XDG_CONFIG_HOME:-$HOME/.config}/dms/plugins/bicShrink`.
Then open **Settings → Plugins → Scan for Plugins**, enable **Built-in Compress**,
and reload during development with:

```bash
dms ipc call plugins reload bicShrink
```

`bic` must be resolvable for the startup check: either on `PATH` or as an
absolute path in the `bic binary` setting. The same value is used for execution.
Without a working binary the shell blocks activation and shows the install hint.

**DMS version note:** developed and verified against DMS 2.1.2 (`dux-shell
2.1.2-1`). That build does not expose a root-level `pillDropAction` property on
`PluginComponent` — assigning it produces
`Cannot assign to non-existent property "pillDropAction"` and the plugin fails to
load. `BarWidget.qml` therefore supplies its own pill with a QtQuick `DropArea`.
Upstream DMS master does expose `pillDropAction`; a future release can simplify
the widget back to the default pill when that API reaches a stable release.

## Usage

### Launcher

Type the trigger followed by a path:

```text
!shrink /home/me/scan.pdf
!shrink 500k /home/me/scan.pdf
!shrink 1,5m /home/me/photo.jpg
!shrink 2mb ~/Downloads/screenshot.png
!shrink 750000 /home/me/paper.pdf
```

The first form returns the four presets:

- **To 500 KB** — 512000 bytes
- **To 1 MB** — 1048576 bytes
- **To 2 MB** — 2097152 bytes
- **Custom…** — uses the `Custom target` setting (default `1 MB`)

The explicit-target form compresses immediately after pre-flight. Target tokens
are compact: `k`/`kb` are binary kilobytes, `m`/`mb` are binary megabytes, a comma
works as the decimal separator, and a bare number is bytes. The minimum target is
10000 bytes.

Paths must be absolute or start with `~`. Relative paths are rejected because the
shell's working directory is not a stable base. Spaces and Unicode are preserved,
and there is no shell expansion, globbing, or quote processing. Each invocation
handles exactly one file.

### Zero-typing gestures

In addition to launcher typing, Built-in Compress supports zero-typing workflows:

- **Dolphin / KDE context menu**: Right-click a supported file and choose
  **Compress with Built-in → To 500 KB / 1 MB / 2 MB**. The installer registers a
  KIO service menu in `~/.local/share/kio/servicemenus/`. This works in KDE
  applications; Open With remains the cross-file-manager fallback.
- **Nautilus context menu**: with `nautilus-python` installed, the same submenu
  appears after `nautilus -q` (the installer prints the hint). The extension is
  installed to `~/.local/share/nautilus-python/extensions/bic_compress.py`.
- **Open With entries**: Right-click any supported file (`.pdf`, `.jpg`, `.png`, `.webp`) in your file manager and choose:
  - **Built-in Compress — 500 KB**
  - **Built-in Compress — 1 MB**
  - **Built-in Compress — 2 MB**
  These named Open With targets override the configured `defaultTarget`.
- **Drag-and-drop gesture**: Drag files directly onto the bar widget to compress them.
- **Picker gesture**: Click the bar widget to open a native file picker dialog and select files without typing.

## Pre-flight warnings

Before compressing, the plugin runs `bic probe --json -- <path>`:

- **Encrypted** input is a hard stop. No compression is attempted.
- **Digitally signed** PDFs and **animated** WebP files produce a warning. No
  compression starts until you confirm.
- The warning toast explains what will be lost. The shell closes the launcher
  after a selection, so the plugin reopens it automatically at `!shrink continue`;
  choose **Continue with warnings** there to proceed. You can also type that query
  yourself later.
- A clean probe goes straight to compression.

The final report's warnings are shown too, except for warnings already confirmed
in pre-flight.

## Results and exit codes

A toast reports the outcome, and a successful run leaves an **Open folder** item
for the output directory. The plugin maps `bic` exit codes as follows:

| Exit | Meaning | Plugin feedback |
|---|---|---|
| 0 | Target reached | Info toast with output size and path |
| 1 | Output produced but target not reached | Info toast that says it is over target |
| 2 | Configuration/usage error | Error toast: check binary, settings, target (minimum 10000 bytes) |
| 3 | Nothing produced, hard failure | Error toast: file cannot be read, probed, or decoded |
| 4 | Nothing produced, target unreachable | Error toast with `min_achievable_bytes` (the closest achievable size) |
| 124 | Timed out after 120 seconds | Error toast that compression was interrupted |

The plugin never overwrites the input; `bic` writes a `-compressed` copy beside the
original or into the configured output directory.

## Settings

- **bic binary** — command name or absolute path (default `bic`)
- **Output directory** — empty writes beside the input
- **Custom target** — target for the Custom preset (default `1 MB`)
- **Compression policy** — `auto`, `document`, or `photo`
- **Allow lower quality** — forwards `--allow-lower-quality`

## Troubleshooting

- **Startup check blocks activation**: install `bic` with
  `cargo install --path crates/bic-cli` and make sure its directory is on `PATH`.
- **Path rejected**: use an absolute path or start with `~`.
- **Target unreachable**: raise the target or enable **Allow lower quality**.
- **No Continue item after a warning**: reopen the launcher and type `!shrink`;
  the pending warning confirmation stays at the top of the plugin's results.
