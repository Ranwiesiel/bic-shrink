# Zero-typing DMS integration — Design Specification

**Status:** Draft for review
**Date:** 2026-11-25
**Scope:** Design only. No implementation is approved by this document.
**Extends:** `docs/superpowers/specs/2026-11-25-dms-launcher-plugin-design.md`

---

## 1. Intent

The current launcher plugin works, but it asks the user to type `!shrink` and a
path. The user wants **zero typing**: hand the file to the shell by a gesture and
get a compressed copy back. All three natural gestures must work, and all three
must feel like one feature rather than three separate tools.

## 2. Goals, non-goals, anti-goals

### Goals

- **Drag**: drop one or more files onto a bar/dock pill → compress to the default
  target.
- **Open With**: right-click a file in Dux Files/Nautilus/Dolphin → Open With →
  Built-in Compress (500 KB / 1 MB / 2 MB) → compress. Multiple selected files
  are accepted.
- **Pick**: click the bar pill → popout → "Pick a file…" → DMS file picker →
  compress.
- One shared compression brain for all three surfaces: one settings namespace,
  one pre-flight warning flow, one report/toast flow.
- Signed/encrypted/animated warnings still appear **before** any output file is
  created, and confirmation is a click, never typed text.
- Everything stays local: no network permission, no uploads, argv arrays only.

### Non-goals

- A destination picker or "save as" dialog; output keeps the engine's
  `-compressed` naming beside the input.
- Conversion, merge, video/audio, batch conversion between formats.
- A full settings UI redesign; add only `defaultTarget`.
- Replacing the launcher. `!shrink <path>` stays as a fourth, text-driven path.

### Anti-goals

- Three enable toggles, three settings stores, or duplicated warning logic.
- A custom bar pill that disables DMS's built-in drop support.
- Typing any confirmation token; the existing `!shrink continue` remains only as
  a compatibility fallback.

## 3. What the platform actually supports (verified)

- A composite manifest is `"type": "composite"` with a `components` map:
  `"launcher"`, `"widget"`, `"daemon"` (plus optional desktop/dash surfaces).
  `startupCheck`, `dependencies`, and the root-level `trigger` remain valid.
  Composite plugins require the enabled flag in
  `~/.config/dms/plugin_settings.json` to be `true`; after changing the type,
  run `dms ipc call plugin-scan rescan` and `dms ipc call plugins enable bicShrink`.
- `PluginComponent` exposes `pillDropAction: function(drop)`. The built-in
  `DropArea` exists **only** in the default pill; a custom `horizontalBarPill`
  bypasses it. Therefore the widget must use the default pill properties
  (`pillIcon`, `pillText`) and set `pillDropAction` on the root.
- `drop` is a QtQuick drop event: `drop.hasUrls`, `drop.urls` (`file://…`),
  `drop.acceptProposedAction()`. Decode with
  `decodeURIComponent(uri.replace(/^file:\/\//, ""))`.
- The built-in picker is `import qs.Modals.FileBrowser` +
  `FileBrowserSurfaceModal { mode: "open"; filters: ["*.pdf","*.png",...];
  onAccepted: paths => … }`; `paths[0]` is an absolute filesystem path.
- A daemon surface can register `IpcHandler { target: "bicShrinkDaemon"; function
  compressFile(path: string, targetBytes: int): string { … } }`, callable as
  `dms ipc call bicShrinkDaemon compressFile <path> <bytes>`. The daemon instance
  is also reachable in-process as
  `PluginService.pluginDaemonInstances["bicShrink"]`.
- Cross-surface state: `PluginGlobalVar { varName: "pendingWarning"; defaultValue:
  null }` backed by `PluginService.setGlobalVar(pluginId, …)`. In-memory only;
  survives surface reloads but not a DMS restart.
- Dux Files has **no** custom context-menu hook, but it lists standard XDG
  `.desktop` applications under "Open With". A `.desktop` file with `Exec=… %F`
  is the supported route.

## 4. Approaches considered

| Approach | Trade-off |
|---|---|
| **A. One composite plugin** (launcher + widget + daemon) with a shared engine | One settings/state namespace, one warning flow, all gestures available at once. Costs a QML refactor and a plugin type change with re-enable. |
| B. Keep the launcher, add two small plugins | Lower risk to the working launcher, but three toggles, three settings stores, duplicated warning logic — directly against "gamau ribet". |
| C. `.desktop` entries calling `bic` directly | Smallest change, but no pre-flight warnings, no toasts, no drop, no picker; two of three gestures missing. |

**Chosen: A**, as agreed with the human partner.

## 5. Design

### 5.1 Files

```
integrations/dms/bic-shrink/
├── plugin.json            # composite: launcher + widget + daemon
├── parser.js              # existing pure parser, extended for paths arrays
├── engine.js              # NEW shared orchestration (probe → confirm → compress)
├── Launcher.qml           # existing text surface, now calls engine.js
├── BarWidget.qml          # NEW pill (drop) + popout (picker + 4 presets)
├── Daemon.qml             # NEW IpcHandler surface
├── StartupCheck.qml       # unchanged
├── Settings.qml           # + defaultTarget
├── desktop/               # NEW three .desktop files
├── open-with.py           # NEW: %F argv → JSON → IPC wrapper (no shell quoting)
├── tests/                 # parser QtTest + manifest/install checks
├── install.sh             # installs plugin + .desktop files
└── README.md
```

### 5.2 Shared engine (the "one brain")

`engine.js` exports `createEngine(host)` where `host` supplies:

- `run(argv, timeoutMs, callback)` — adapter over `Proc.runCommand`
- `notify(title, message, isError)` — adapter over `ToastService`
- `getSetting(key, fallback)` / `pluginId` — settings adapter
- `getPending()` / `setPending(value)` — adapter over `PluginGlobalVar`
- `openConfirmation()` — adapter that reopens the launcher/popout

It exposes `start(paths, targetBytes)`, `confirm()`, `cancel()` and emits results
through a host-provided `onResult(report)` callback. It owns no Qt imports and no
I/O of its own, so it can be unit-tested with a fake host in QtTest.

Flow: probe each path → if encrypted, hard stop; if signed/animated, store
`{paths, targetBytes, warnings}` in pending state, notify once with readable
reason, and call `openConfirmation()`; **no compress process starts**. `confirm()`
re-checks pending state and runs `bic compress --target … --json -- <paths…>`,
then maps exit code and `JobReport` with `parser.js`. Batch inputs produce one
report with per-file statuses; partial success is reported as partial.

**Concurrency (builder call, settled):** one job at a time. A global `busy` flag
rejects a second request with a toast instead of queueing; `pendingWarning`
stays a single object. This keeps the confirmation UI a single click and matches
the engine's own sequential-by-design runner.

**Daemon capability (verified):** DMS's `ExampleCompositePlugin/CompositeDaemon.qml`
uses `Process`, `StdioCollector`, `ToastService`, and `IpcHandler` in a daemon
surface, so the daemon can own a real engine instance and run `bic` independently
of any visual surface.

Each surface instantiates its own engine with its own adapters; pending state is
shared through `PluginGlobalVar`, so a confirmation raised by Open With can be
clicked in the widget popout or the launcher.

### 5.3 The three gestures

1. **Drag** — `BarWidget.qml` uses the default pill with
   `pillDropAction: function(drop) { … }`, collects `drop.urls`, decodes them to
   paths, and calls `engine.start(paths, defaultTarget)`. Multiple files are
   accepted and compressed as one batch.
2. **Open With** — three `.desktop` files call a small Python wrapper,
   `open-with.py <bytes> %F`, which JSON-encodes the argv file list and invokes
   `dms ipc call bicShrinkDaemon compressFiles <json> <bytes>` with an argv array
   (no shell quoting). The daemon's `IpcHandler` exposes
   `compressFiles(pathsJson: string, targetBytes: int)`, parses the JSON array,
   and calls the engine with the full list. This avoids guessing where a filename
   with spaces ends and the next file begins.
3. **Pick** — pill click opens `popoutContent`; a `DButton` opens
   `FileBrowserSurfaceModal` with `mode: "open"` and the four supported
   extensions; `onAccepted: paths => engine.start(paths, chosenTarget)`. Four
   small target buttons (or a dropdown) sit beside it; default from settings.

Launcher (`!shrink …`) keeps working through the same engine, including
`!shrink continue` as a compatibility alias for confirmation.

### 5.4 Confirmation without typing

When pre-flight finds a warning, `engine.start()` stores pending state and calls
`openConfirmation()`. The verified mechanism is the same one already working in
the shipped plugin:
`Quickshell.execDetached(["dms", "ipc", "call", "launcher", "openQuery", "!shrink continue"])`
— it reopens the launcher with a clickable **Continue with warnings** item. The
widget popout may additionally show a confirmation row bound to
`PluginGlobalVar`, but no new modal or notification-action API is required. No
output file exists until the user clicks. `confirm()` clears pending state before
compressing; `!shrink continue` remains a compatibility alias.

### 5.5 Settings and install

- Add `defaultTarget` (`SelectionSetting`: 500k / 1m / 2m, default 500k), used by
  drag, picker, and the generic Open With entry.
- Three named `.desktop` entries let the user choose the target in the file
  manager. `install.sh` copies them to `~/.local/share/applications` and runs
  `update-desktop-database` when available.
- `StartupCheck.qml` unchanged: `bic` must be on PATH.
- After changing `type` to composite, install script prints the rescan/enable
  commands; existing `enabled: true` in `plugin_settings.json` is preserved.

### 5.6 Safety

- No `"network"` permission.
- Drop URLs are decoded and passed as argv elements after `--`; no shell string.
- Never overwrite the input; engine retains `-compressed` naming and atomic
  writes.
- `Proc.runCommand` `owner` is each surface root, so a reload cancels pending
  jobs; the engine's `cancel()` clears pending confirmation.
- `.desktop` `Exec` uses argv-style quoting and does not interpolate untrusted
  text into a shell.

## 6. Verification

- QtTest: parser suites stay green; new `engine.js` tests with a fake host cover
  probe→warn→no-compress, confirm→compress, encrypted hard stop, batch partial
  success, and exit-code mapping.
- `qmllint` on all QML; manifest check extended to assert composite components,
  `trigger`, three `.desktop` files, and no network permission.
- Real DMS smoke on this machine:
  - drag a file onto the bar pill (manual — needs pointer automation or the user),
  - `dms ipc call bicShrinkDaemon compressFile <path> 512000` (emulates Open With),
  - pill click → picker → file → compression,
  - signed PDF from Open With: warning appears, no output until confirmation,
  - encrypted PDF: hard stop,
  - multi-file drop/open-with produces one report with per-file statuses.
- `cargo test --workspace` unchanged (no Rust changes).

## 7. Risks and decisions left to the builder

| Risk | Mitigation / decision |
|---|---|
| Custom pill kills built-in drop | Use default pill only; no custom `horizontalBarPill`. |
| `%F` with spaces/emoji | `open-with.sh` receives `%F` as separate argv elements and JSON-encodes them, so no delimiter guessing; paths are still passed to `bic` as argv after `--`. |
| Three surfaces drift apart | All call `engine.js`; `PluginGlobalVar` is the only shared runtime state. |
| Composite type change breaks enablement | Install script prints rescan + enable commands; keep `enabled` flag untouched. |
| Confirmation via launcher/popout is still two clicks | Accepted: zero typing was the requirement, not zero clicks. Builder may improve with a notification action if DMS supports one. |

Builder calls (not decided by the human partner): exact `.desktop` file names,
and the popout's target control (buttons vs dropdown). Named `.desktop` targets
win over `defaultTarget` as specified in §5.5.

## 8. Approval gate

No implementation is approved until this design is reviewed and accepted.
