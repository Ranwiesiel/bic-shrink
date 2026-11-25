# DMS (Dux Shell) launcher plugin — Design Specification

**Status:** Draft for review
**Date:** 2026-11-25
**Scope:** Design only. No plugin code is approved by this document.
**Upstream spec:** `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`

---

## 1. Intent

A user of Dank Material Shell (now **Dux Shell**, DMS) should be able to compress a
PDF or image to a hard upload limit without leaving the shell's keyboard workflow
and without any data leaving the machine. The compression engine already exists in
this repository as the local `bic` CLI; this project adds a thin DMS launcher
plugin that exposes it as four familiar verbs and reports the result back through
DMS notifications.

Everything runs on the user's own device. The plugin never uploads a file, never
talks to a server, and never asks for the `network` permission.

## 2. Goals, non-goals, anti-goals

### Goals

- Trigger compression from the DMS launcher with `!shrink <path>`.
- Offer the four verbs from the product spec: To 500 KB, To 1 MB, To 2 MB, and a
  custom target typed into the launcher.
- Call the already-installed `bic` binary with argv arrays, parse its `--json`
  report, and show success, unreachable target, warnings, and output path.
- Offer "open output folder" from the result.
- Show `signature_invalidated`, `encrypted`, and `animated_refused` **before**
  starting compression, per spec §7.5/§10, by calling a new `bic probe --json`
  subcommand and asking for confirmation when a warning is present.
- Fail loudly and early when `bic` is missing, using the DMS dependency check.
- Keep all settings per-user in DMS plugin settings.

### Non-goals (v1)

- Widget, desktop, daemon, dash, or composite surfaces. Launcher only.
- Batch/multi-file input. The engine supports batches; the launcher parser does
  not. One path per invocation, v1.
- Building a file picker, drag-and-drop, or a custom GUI. `bic-gui` is an M0 stub
  and is not part of this project.
- Reading or writing the engine's planned `config.toml` (§8.4 of the spec). The
  plugin passes CLI flags explicitly instead.
- Merge-to-PDF, video/audio, OCR, conversion, or any format change.
- Packaging the Rust binary into a DMS package. Installation stays two steps.

### Anti-goals

- Never overwrite an input (the engine already guarantees this; the plugin must
  not work around it).
- Never silently accept an over-budget output or hide a warning from the report.
- Never build a command string with an untrusted path in it: no `sh -c`, no
  interpolation. argv arrays only, with `--` before the path.
- No `"network"` permission in `plugin.json`.

## 3. Constraints and facts the design rests on

- DMS is a Wayland desktop shell built with Quickshell (QML) and a Go backend.
  Plugin docs used here: <https://duxlabs.dev/docs/dms/plugin-development> and
  <https://duxlabs.dev/docs/dms/plugins-overview> (2.1 stable).
- Plugins live in `~/.config/dms/plugins/<id>/` and are enabled under Settings →
  Plugins. Live reload: `dms ipc call plugins reload <id>`.
- A launcher plugin is `"type": "launcher"` with a `trigger`; its root is a
  `QtObject` exposing `getItems(query)` and `executeItem(item)`. It may also
  expose `getContextMenuActions(item)`, `getCategories()`, and emit `itemsChanged`.
- Useful host APIs:
  - `Proc.runCommand(id, argv, callback, debounceMs, timeoutMs, owner)` from
    `qs.Common`. `id: null` is a one-shot; `owner` cancels pending work when the
    component dies. The callback receives `(stdout, exitCode)` — **not stderr**.
  - `ToastService.showInfo(title, message)` / `showError(title, message)`.
  - `Quickshell.execDetached(argv)` for opening a folder.
  - `PluginSettings` + `StringSetting` / `ToggleSetting` / `SelectionSetting`;
    `pluginData` auto-syncs settings into plugin components.
  - `startupCheck` + `dependencies` in `plugin.json`: a non-visual `QtObject`
    with `check(done)` can block activation with `{ title, details }`.
- `bic` contract that the plugin consumes:
  `bic compress --target <bytes> [--policy auto|document|photo]
  [--allow-lower-quality] [--out-dir DIR] [--json] -- <path>...`
  Exit codes: 0 all reached, 1 partial, 2 usage, 3 nothing produced with a hard
  failure, 4 nothing produced and all unreachable. `--json` prints one
  `JobReport` with per-file `status`, `reached`, `out_bytes`,
  `min_achievable_bytes`, `warnings`, and `output`.
- The encoders are native C libraries (mozjpeg, libwebp, oxipng). `bic` must be
  installed and executable on the same machine as DMS.
- **New engine surface required by this project:** `bic probe --json -- <path>`.
  It prints one JSON object and exits 0, or exits 2 if the path cannot be read or
  probed. Wire shape (schema 1):

  ```json
  {
    "schema": 1,
    "input": "/home/me/transcript.pdf",
    "kind": "pdf",
    "width": 0,
    "height": 0,
    "pages": 12,
    "encrypted": false,
    "signed": true,
    "animated": false
  }
  ```

  `kind` is one of `jpeg | png | webp | pdf | unsupported`. Fields come straight
  from `bic_core::probe::probe(path)`; no new detection heuristics. PDF probing
  already calls `analyse()`, so the cost is the engine's existing analysis pass.
  This subcommand is the only Rust change in the project.

## 4. Approaches considered

| Approach | Shape | Trade-off |
|---|---|---|
| **A. Launcher plugin** (`type: launcher`) | Query-driven: `!shrink /path/file.pdf` → four result items → one local `bic` call | Smallest QML surface; no file picker needed; fits the shell's keyboard workflow. Downside: the user types or pastes a path, and there is no persistent progress window. |
| B. Widget pill + popout (`type: widget`) | Bar button with target verbs, path field, progress and result in a popout | Most faithful to the spec's "menu-first" UX and more discoverable. Downside: substantially more QML, and still needs a typed/pasted path because no drag-and-drop API was found. |
| C. Daemon watcher (`type: daemon`) | Watches a configured folder, compresses new files unattended | Closest to "presets run unattended". Downside: implicit file selection, needs idempotency rules (skip `-compressed`, skip partially written files), and is easy to misconfigure into surprising behaviour. |

**Chosen: A.** It reuses the CLI and its JSON contract almost unchanged — the one
addition is the small `probe` subcommand needed for pre-flight warnings — and is
the cheapest way to validate the integration. B can be added later as a second
surface of a `composite` plugin, sharing settings and state, if the typed-path
workflow proves unpopular. C stays a separate future project.

## 5. How it will work (decided parts)

### 5.1 Plugin identity and files

Proposed id: `bicShrink`, trigger `!shrink`, icon `compress` (builder may substitute
an available Material icon name). Target DMS: 2.1 stable; declare
`"requires_dms": ">=2.1.0"`.

Directory in this repository: `integrations/dms/bic-shrink/`.

```
integrations/dms/bic-shrink/
├── plugin.json          # id, trigger, component, settings, permissions, startupCheck
├── Launcher.qml         # QtObject: getItems / executeItem / context menu
├── Settings.qml         # PluginSettings: binary, last custom target, policy, out dir, lower quality
├── StartupCheck.qml     # non-visual dep check for `bic`
├── parser.js            # pure JS: parseQuery(), formatReport(), pure functions
├── tests/tst_parser.qml # QtTest cases for parser + report mapping
├── install.sh           # symlink/copy into ~/.config/dms/plugins/bicShrink
└── README.md            # two-step install, usage, exit-code meanings
```

`plugin.json` permissions: `"process"`, `"settings_read"`, `"settings_write"`.
No `"network"`.

### 5.2 Query grammar

`parseQuery(query)` receives everything after the trigger, trimmed.

1. If the remainder is empty → one hint item showing the expected form.
2. If the first whitespace-delimited token matches a size token
   (`500k`, `1.5 MB`, `1,5m`, `2mb`, or a bare byte count), treat it as the target
   and the rest of the string as one path. This is the Custom verb — there is no
   separate dialog in v1.
3. Otherwise the whole remainder is the path, and four result items are returned:
   `To 500 KB` (512000), `To 1 MB` (1048576), `To 2 MB` (2097152), and
   `Custom…` using `lastCustomTarget` from settings.
4. A leading `~` in a path is expanded to the user's home directory. A relative
   path, a size token without a path, or any other malformed query produces a
   single **hint/error result item** (with an `error:` action whose execution
   shows one toast). It does not toast on every keystroke, because `getItems`
   runs on each query change. The DMS process working directory is not a stable
   base for relative paths. No shell expansion, globbing, or quote processing.
5. The path is kept as one string, spaces and Unicode included. It is never split
   into multiple paths in v1.

`parseQuery()` is pure and returns a discriminated result
(`hint | error | presets | direct`), with all UI feedback delegated to
`executeItem`. Result item actions are encoded as `shrink:<targetBytes>:<path>`;
parsing splits on the first two colons only.

### 5.3 Execution and pre-flight

On `executeItem(item)` for a `shrink:` action:

- Guard with a `busy` flag on the launcher root so a second click during a run is
  ignored with an informational toast.
- **Pre-flight:** call `Proc.runCommand(null, [binary, "probe", "--json", "--",
  path], probeCallback, 0, 15000, root)` once. `probeCallback` parses the JSON and
  derives warnings: `signed → signature_invalidated`, `encrypted → encrypted`,
  `animated → animated_refused`. If any are present, **do not compress yet**:
  emit a warning result item carrying `continue:<targetBytes>:<path>` whose
  execution re-enters `executeItem` with `preflightDone = true`. The warning item
  states what will be lost, e.g. "This PDF is digitally signed — the compressed
  copy will not be signed." Encrypted inputs are reported as a hard stop in the
  same step rather than offering a pointless retry.
  With no warnings, continue directly to compression.
- Build argv: `["<bicBinary>", "compress", "--target", String(targetBytes), "--json"]`,
  then `--policy <policy>` when policy is not `auto`, `--allow-lower-quality` when
  enabled, `--out-dir <dir>` when configured, then `"--"` and the path as the
  final element. No shell anywhere in this path.
- Call `Proc.runCommand(null, argv, callback, 0, 120000, root)`. The 120 s timeout
  covers the engine's optional Ghostscript fallback, which itself has a 120 s
  timeout. `owner` prevents a callback after plugin reload.
- Show a short-lived `ToastService.showInfo("Compressing", ...)` before the call.
  A launcher surface has no persistent progress window; this is an accepted
  deviation from spec §9.1 for v1, revisited if a widget surface is added.

### 5.4 Interpreting the report

`callback(stdout, exitCode)`:

- `exitCode === 124` → timeout error toast.
- Exit 2 → configuration error toast (bad binary path, bad settings, or a target
  below the engine's 10 KB floor).
- Exit 3 → hard failure toast. The report has no free-text reason field, so the
  message stays generic ("cannot read, probe, or decode this file").
- Exit 4 → "target unreachable; closest <min_achievable_bytes> bytes" and a hint
  to enable lower quality in settings or type a larger target.
- Exit 0/1 → parse `stdout` with `JSON.parse`, take `files[0]`, and show input,
  output, before/after bytes and `reached`. Exit 1 with one input means the file
  was produced but did not reach the target; say so explicitly, never call it a
  full success.
- Always surface `warnings` from the report verbatim-mapped to readable strings:
  `signature_invalidated`, `encrypted`, `animated_refused`, `unsupported_format`.
  Do not filter or downgrade them. Warnings already confirmed in pre-flight are
  shown once there; the final report's copy is still parsed but not repeated as a
  second toast for the same warning.
- `stderr` is not delivered by `Proc.runCommand`; the design accepts that
  diagnostics come from the report. If a later version needs stderr, switch that
  call to `Quickshell.Io.Process` with a `SplitParser` on stderr.

**Result item model (builder call):** the launcher keeps a `lastResult` property
on its root containing `{ output, input, reached, outBytes }`. After a successful
callback it emits `itemsChanged` (and calls
`pluginService.requestLauncherUpdate(pluginId)` when available) so a new item
`Open folder: <output>` appears in the launcher. That item carries
`folder:<path>` in its action and runs
`Quickshell.execDetached(["xdg-open", dirName])`. If DMS closes the launcher after
`executeItem`, the result toast still shows the output path and the item is there
on the next launch; the design does not depend on the launcher staying open.
Before the first successful run there is no folder item.

### 5.5 Settings and startup check

- `bicBinary` (`StringSetting`, default `bic`) — command name or absolute path.
- `outDir` (`StringSetting`, default empty) — empty means beside the input.
- `lastCustomTarget` (`StringSetting`, default `1 MB`) — used by the `Custom…`
  preset; the three fixed presets are not configurable.
- `policy` (`SelectionSetting`: auto / document / photo, default auto).
- `allowLowerQuality` (`ToggleSetting`, default false) — forwarded as the flag.

**Settings wiring (builder call):** DMS documents `pluginData` auto-sync on
`PluginComponent`, but launcher examples read settings through `pluginService`.
The launcher root therefore declares `property var pluginService: null` and reads
`pluginService.loadPluginData(pluginId, key, default)` in
`Component.onCompleted`, with one refresh on `itemsChanged` if the host provides
a `pluginDataChanged` signal. It does not assume launcher `pluginData` injection.

`StartupCheck.qml` requires `bic` **on PATH** in v1: it runs
`["bic", "--version"]`. On success, call `done(null)`. On failure, call
`done({ title: "bic is required", details: ... })` with install instructions
(`cargo install --path <repo>/crates/bic-cli`, or a packaged build) and the hint
to put the binary or a symlink in a PATH directory. A `bicBinary` value outside
PATH can still be used for execution after the plugin is enabled, but cannot by
itself satisfy the startup check; this is a deliberate v1 limitation.

### 5.6 Installation and distribution

1. Install `bic` on the machine (`cargo install --path crates/bic-cli`, or a future
   package).
2. `git clone` this repository's `integrations/dms/bic-shrink/` into
   `~/.config/dms/plugins/bicShrink` (or symlink it for development).
3. Settings → Plugins → Scan for Plugins → enable "Built-in Compress"; then check
   `dms ipc call plugins reload bicShrink` during development.

Registry submission (`plugins.duxlabs.dev`) is out of scope for v1. If it is done
later, DMS keeps managed installs pinned in `~/.config/dms/plugins.lock.json`.

## 6. Verification the builder should perform

- `tests/tst_parser.qml` (QtTest) covers: empty query, the four presets, decimal
  and comma targets, a path with spaces and an emoji, a leading `~` path, a
  relative path rejection, and report mapping for each exit code including all
  four warning strings and `min_achievable_bytes`.
- A fake `bic` script returning canned probe/report pairs lets the pre-flight,
  exit-code and warning tests run without the native encoders. Confirm the argv
  it receives ends with `-- <path>` and contains no shell metacharacters, and
  that no `compress` call happens until the `continue:` confirmation is executed.
- Rust-side tests for the new `probe` subcommand: `corpus/signed.pdf` → `signed:
  true`, `corpus/encrypted.pdf` → `encrypted: true`, `corpus/anim.webp` →
  `animated: true`, `corpus/photo.jpg` → all three false, and a missing path →
  exit 2. Re-run `cargo test --workspace` and `cargo fmt --all -- --check`.
- Manual smoke test on a real DMS session:
  `!shrink ~/corpus/photo.jpg`, `!shrink 500k ~/corpus/scanned.pdf`, and the
  failure fixtures `corpus/corrupt.pdf`, `corpus/anim.webp`,
  `corpus/signed.pdf`, plus a path containing spaces and CJK/emoji. For
  `signed.pdf`, verify no output file exists until the confirmation item is used.
- Verify that enabling the plugin with no `bic` on PATH is blocked with the
  dependency toast, and that no `network` permission is requested anywhere.

## 7. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Typed paths are awkward | Presets need only `!shrink <path>`; `~` expansion; future widget surface if usage shows it matters |
| `Proc.runCommand` hides stderr | Report-driven messages; documented generic hard-failure text; optional switch to `Quickshell.Io.Process` |
| Long PDF jobs hit the tool timeout | 120 s timeout, matching the engine's Ghostscript ceiling |
| Plugin reload during a job | `owner: root` cancels pending work; `busy` guard blocks duplicate jobs |
| Custom target silently lowers quality | `--allow-lower-quality` stays a separate, explicit setting and is never implied by a small target |
| No progress surface | Accepted v1 deviation; toast at start and end, revisit with a widget surface |
| Pre-flight probe adds a process per job | ~tens of ms; PDF probing reuses the engine's existing analysis; measure in smoke tests |
| Probe passes but file changes before compression | TOCTOU gap is inherent to a two-process flow; the final `JobReport` warnings are still shown, so no warning is lost |

### Resolved question O1

Spec §7.5/§10 requires `signature_invalidated` before the job starts. **Decision:
honour it.** Add `bic probe --json` as the only Rust change, and gate compression
on the user's confirmation whenever pre-flight finds a warning. Report-only
warnings were rejected because a user could otherwise submit a compressed signed
PDF without noticing the signature was lost.

## 8. Left to the builder

- Exact Material icon name and final user-facing strings (English in v1; a
  `translations/` folder can be added later).
- The concrete test-runner command for the QML tests on the target machine
  (`qmltestrunner` was not verified in this environment).
- Registry metadata and catalog submission, if the plugin is published later.

No implementation is approved until this design is reviewed and accepted.
