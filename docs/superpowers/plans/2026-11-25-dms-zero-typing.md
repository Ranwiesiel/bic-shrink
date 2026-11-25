# Zero-typing DMS Integration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the existing `!shrink` launcher plugin into one composite DMS plugin where a user can compress by dragging a file to the bar, using Open With, or picking a file in a dialog — with no typed command or path.

**Architecture:** A single `engine.js` module owns the probe → warn → confirm → compress → report flow and is driven by host adapters supplied by each surface. The plugin becomes a `composite` with `launcher`, `widget`, and `daemon` components sharing settings and one `PluginGlobalVar` for pending confirmation. The daemon exposes `IpcHandler` so `.desktop` Open With entries can hand over paths through a small Python wrapper without shell quoting.

**Tech Stack:** QML/Quickshell + DMS 2.1 composite plugin API; pure JS modules with QtTest; Python 3 for the Open With wrapper; XDG `.desktop` entries; existing Rust `bic` CLI unchanged.

**Spec:** `docs/superpowers/specs/2026-11-25-dms-zero-typing-design.md`

## Global Constraints

- Everything local. No `"network"` permission. `bic` argv arrays only; path(s) always after `--`; no `sh -c` with untrusted paths.
- Plugin id stays `bicShrink`; launcher trigger stays `!shrink`; target presets stay **512000 / 1048576 / 2097152** bytes; engine floor **10000** bytes.
- Composite manifest: `"type": "composite"`, `components` map with `launcher`, `widget`, `daemon`; root `trigger` retained; `startupCheck` and `dependencies` retained; `requires_dms: ">=2.1.0"`.
- Only one job at a time; a second request is rejected with a toast. `pendingWarning` is a single object.
- Pre-flight gate: signed/animated → confirmation click before any output; encrypted → hard stop; no output before confirmation.
- Widget must use DMS's **default pill** so `pillDropAction` works; no custom `horizontalBarPill`.
- Confirmation is a click via `dms ipc call launcher openQuery '!shrink continue'`; no typed token required.
- Verification: `cargo test --workspace` unchanged and green; QtTest suites green; `qmllint` reports no syntax errors; manifest checks green; plugin reloads and is `loaded` in DMS.
- Commit after each task. Commit subjects: `feat(dms): ...`.

## Review Focus

1. **A signed PDF arriving via Open With or drop** — no `-compressed.pdf` may exist until the user clicks confirmation. Pinned in Task 1 (fake-host engine test: probe warns → no compress call until `confirm()`) and Task 3 smoke.
2. **An encrypted PDF from any surface** — hard stop at probe, no compress call and no output. Pinned in Task 1 and Task 2 smoke.
3. **A filename with spaces, CJK/emoji, or several files from `%F`** — paths must be JSON-encoded by the wrapper and passed as argv elements after `--`, not split on spaces. Pinned in Task 3 (wrapper test + fake IPC smoke).
4. **A multi-file batch where one input fails** — one `JobReport` with per-file statuses, reported as partial, never as full success. Pinned in Task 1 (fake-host batch test).
5. **Changing the plugin type to composite while it was enabled as a launcher** — the plugin must still be enabled and `loaded` after rescan/re-enable. Pinned in Task 2 (manifest check + `dms ipc call plugins list`).

---

### Task 1: Shared compression engine

**Files:**
- Create: `integrations/dms/bic-shrink/engine.js`
- Test: `integrations/dms/bic-shrink/tests/tst_engine.qml`

**Interfaces:**
- Consumes: `parser.js` functions `probeWarnings`, `warningText`, `formatReport`, `reportWarnings`, `parseTargetToken` (all already exported).
- Produces: `createEngine(host)` → object with `start(paths: string[], targetBytes: number): boolean`, `confirm(): boolean`, `cancel(): void`.
- Host contract (exact keys): `pluginId: string`, `parser: object`, `run(argv: string[], timeoutMs: number, callback(stdout: string, exitCode: number)): void`, `notify(title: string, message: string, isError: boolean): void`, `getSetting(key: string, fallback): value`, `getPending(): object|null`, `setPending(value: object|null): void`, `onResult(report: object|null, exitCode: number): void`, `openConfirmation(): void`.

- [ ] **Step 1: Write the failing QtTest suite**

Create `integrations/dms/bic-shrink/tests/tst_engine.qml`:

```qml
import QtTest
import "../engine.js" as Engine
import "../parser.js" as Parser

TestCase {
    name: "Engine"

    property var calls: []
    property var pending: null
    property var result: null

    function makeHost(probeJson, compressJson, compressExit) {
        var self = this;
        return {
            pluginId: "bicShrink",
            parser: Parser,
            run: function (argv, timeoutMs, cb) {
                self.calls.push(argv.slice());
                if (argv[1] === "probe") cb(JSON.stringify(probeJson), 0);
                else cb(JSON.stringify(compressJson), compressExit === undefined ? 0 : compressExit);
            },
            notify: function (title, message, isError) {
                self.calls.push(["notify", title, message, isError]);
            },
            getSetting: function (key, fallback) { return fallback; },
            getPending: function () { return self.pending; },
            setPending: function (value) { self.pending = value; },
            onResult: function (report, exitCode) {
                self.result = {report: report, code: exitCode};
            },
            openConfirmation: function () { self.calls.push(["openConfirmation"]); }
        };
    }

    function compressCalls() {
        var n = 0;
        for (var i = 0; i < calls.length; i++)
            if (calls[i][1] === "compress") n++;
        return n;
    }

    function init() {
        calls = [];
        pending = null;
        result = null;
    }

    function test_signed_warning_blocks_compress_until_confirm() {
        var e = Engine.createEngine(makeHost({signed: true, encrypted: false, animated: false},
                                             {files: [{status: "ok", reached: true, out_bytes: 480000}]}));
        compare(e.start(["/tmp/a.pdf"], 512000), true);
        compare(compressCalls(), 0);
        verify(pending !== null);
        compare(pending.warnings[0], "signature_invalidated");
        compare(calls[calls.length - 1][0], "openConfirmation");
        compare(e.confirm(), true);
        compare(compressCalls(), 1);
        compare(calls[compressCallIndex()].slice(-1)[0], "/tmp/a.pdf");
        compare(result.code, 0);
        compare(pending, null);
    }

    function compressCallIndex() {
        for (var i = 0; i < calls.length; i++)
            if (calls[i][1] === "compress") return i;
        return -1;
    }

    function test_encrypted_is_a_hard_stop() {
        var e = Engine.createEngine(makeHost({signed: false, encrypted: true, animated: false}, {}));
        compare(e.start(["/tmp/e.pdf"], 512000), true);
        compare(compressCalls(), 0);
        compare(pending, null);
        compare(calls[0][0], "notify");
    }

    function test_batch_partial_success_is_reported() {
        var report = {files: [
            {status: "ok", reached: true, out_bytes: 100},
            {status: "unreachable", reached: false, min_achievable_bytes: 610000}
        ]};
        var e = Engine.createEngine(makeHost({signed: false, encrypted: false, animated: false}, report, 1));
        compare(e.start(["/tmp/a.jpg", "/tmp/b.pdf"], 512000), true);
        compare(compressCalls(), 1);
        compare(result.code, 1);
        compare(result.report.files.length, 2);
    }

    function test_second_job_is_rejected_while_busy() {
        var e = Engine.createEngine(makeHost({signed: false, encrypted: false, animated: false}, {files: []}));
        compare(e.start(["/tmp/a.jpg"], 512000), true);
        compare(e.start(["/tmp/b.jpg"], 512000), false);
    }
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run (from `integrations/dms/bic-shrink`):

```bash
QT_QPA_PLATFORM=offscreen /usr/lib/qt6/bin/qmltestrunner -input tests
```

Expected: FAIL — `engine.js` missing / `createEngine` undefined.

- [ ] **Step 3: Implement `createEngine(host)` in `engine.js`**

Write top-level JS with `createEngine(host)` returning `{start, confirm, cancel}`. Rules:
- `start`: reject when a batch or confirmation is already active; probe each path with `host.run([binary, "probe", "--json", "--", path], 15000, cb)` where `binary` comes from `host.getSetting("bicBinary", "bic")`; on exit 124 or non-zero notify an error and stop; parse stdout; if `encrypted` → notify error and stop; collect `host.parser.probeWarnings(probe)`.
- With warnings: set `host.setPending({paths, targetBytes, warnings})`, notify once using `host.parser.warningText`, call `host.openConfirmation()`, return `true` without any compress call.
- Without warnings: run compress directly.
- `compress`: argv `[binary, "compress", "--target", String(targetBytes), "--json"]`, then `--policy <p>` when `getSetting("policy","auto")` is non-auto, `--allow-lower-quality` when the setting is true, `--out-dir <d>` when set, then `"--"` and every path; `host.run(argv, 120000, cb)`; on callback call `host.onResult(parsedReportOrNull, exitCode)` and clear pending/busy.
- `confirm`: only when pending exists, clear it, then run compress with the stored paths/target.
- `cancel`: clear pending and busy; expose no extra API.

- [ ] **Step 4: Run the test to verify it passes**

Run the Step 2 command.
Expected: PASS — `Totals: 6 passed, 0 failed` (4 new functions + init/cleanup, plus the existing 9 parser tests = 15 total).

- [ ] **Step 5: Commit**

```bash
git add integrations/dms/bic-shrink/engine.js integrations/dms/bic-shrink/tests/tst_engine.qml
git commit -m "feat(dms): add shared zero-typing compression engine"
```

---

### Task 2: Composite plugin surfaces

**Files:**
- Modify: `integrations/dms/bic-shrink/plugin.json`
- Create: `integrations/dms/bic-shrink/BarWidget.qml`
- Create: `integrations/dms/bic-shrink/Daemon.qml`
- Modify: `integrations/dms/bic-shrink/Launcher.qml`
- Modify: `integrations/dms/bic-shrink/Settings.qml`
- Modify: `integrations/dms/bic-shrink/tests/check_manifest.py`

**Interfaces:**
- Consumes: Task 1's `Engine.createEngine(host)` with the exact host keys; existing `parser.js`; `Proc.runCommand`, `ToastService`, `PluginGlobalVar`, `FileBrowserSurfaceModal`.
- Produces: composite plugin id `bicShrink` with `components: {launcher, widget, daemon}`; daemon IPC target `bicShrinkDaemon` with `compressFiles(pathsJson: string, targetBytes: int): string`; widget drop target and picker; `defaultTarget` setting.

- [ ] **Step 1: Extend the manifest check to require composite fields**

In `tests/check_manifest.py`, add assertions:

```python
assert m["type"] == "composite", m
assert m["components"]["launcher"] == "./Launcher.qml", m
assert m["components"]["widget"] == "./BarWidget.qml", m
assert m["components"]["daemon"] == "./Daemon.qml", m
assert m["trigger"] == "!shrink", m
```

Also assert every `components` path exists and that `"network"` is absent (already present).

- [ ] **Step 2: Run the check to verify it fails**

Run: `python3 integrations/dms/bic-shrink/tests/check_manifest.py`
Expected: FAIL — `type` is still `launcher` / widget missing.

- [ ] **Step 3: Convert `plugin.json` to composite**

Set `"type": "composite"`, add `"capabilities": ["daemon", "dankbar-widget", "launcher"]`, add the `components` map above, keep `trigger`, `startupCheck`, `dependencies: ["bic"]`, `requires_dms: ">=2.1.0"`, and permissions exactly `process`, `settings_read`, `settings_write`.

- [ ] **Step 4: Write `Daemon.qml`**

Imports: `QtQuick`, `Quickshell.Io`, `qs.Common`, `qs.Services`, `qs.Modules.Plugins`. Root: `PluginComponent` with `pluginId: "bicShrink"`. Instantiate one engine whose host uses `Proc.runCommand` with `owner: root`, `ToastService`, `pluginService.loadPluginData`, and `PluginService.get/setGlobalVar("bicShrink", "pendingWarning", null)`. Register:

```qml
IpcHandler {
    target: "bicShrinkDaemon"
    function compressFiles(pathsJson: string, targetBytes: int): string { ... }
}
```

`compressFiles` parses `pathsJson` as a string array, calls `engine.start(paths, targetBytes)`, and returns `"started"` or `"busy"`.

- [ ] **Step 5: Write `BarWidget.qml`**

Root `PluginComponent` using **default pill only**: set `pillIcon`, `pillText`, and
`pillDropAction: function(drop) { ... }`. From the drop event read `drop.hasUrls` / `drop.urls`, decode `file://…` with `decodeURIComponent(uri.replace(/^file:\/\//, ""))`, call `host.engine.start(paths, defaultTarget)`, then `drop.acceptProposedAction()`.

`popoutContent: Component { PopoutComponent { … } }` containing:
- a `DButton` "Pick file…" that opens `FileBrowserSurfaceModal` (`import qs.Modals.FileBrowser`, `mode: "open"`, `filters: ["*.pdf","*.jpg","*.jpeg","*.png","*.webp"]`, `bucket: "bicShrink"`, `onAccepted: paths => engine.start(paths, selectedTarget)`);
- four target controls (500 KB / 1 MB / 2 MB / default from settings) whose click sets `selectedTarget`;
- a confirmation row bound to `PluginGlobalVar { varName: "pendingWarning" }` with a "Continue with warnings" button calling `engine.confirm()`;
- a result line showing the last `onResult` summary. Keep `popoutWidth: 380`, `popoutHeight: 320`.

- [ ] **Step 6: Refactor `Launcher.qml` onto the shared engine**

Replace its inline probe/compress pipeline with an engine instance using launcher adapters: `run` → `Proc.runCommand` with `owner: root`, `notify` → `ToastService`, `getSetting` → existing `loadSettings` values, pending via `PluginGlobalVar`, `openConfirmation` → existing `Quickshell.execDetached(["dms","ipc","call","launcher","openQuery","!shrink continue"])`. Keep all existing actions (`shrink`, `continue`, `folder`, `error`, `hint`) and the trigger-stripping behavior in `parser.js` unchanged.

- [ ] **Step 7: Add `defaultTarget` to `Settings.qml`**

Add one `SelectionSetting { settingKey: "defaultTarget"; options: 500k / 1m / 2m; defaultValue: "500k" }`. Keep the other five settings unchanged.

- [ ] **Step 8: Run checks and reload the live plugin**

```bash
python3 integrations/dms/bic-shrink/tests/check_manifest.py
/usr/lib/qt6/bin/qmllint integrations/dms/bic-shrink/{BarWidget,Daemon,Launcher,Settings,StartupCheck}.qml
dms ipc call plugin-scan rescan
dms ipc call plugins enable bicShrink
dms ipc call plugins status bicShrink
```

Expected: manifest ok; no `Syntax error` lines; status `loaded`. Unresolved `qs.*` import warnings are acceptable without a DMS checkout.

- [ ] **Step 9: Smoke test the three surfaces on DMS**

- `dms ipc call bicShrinkDaemon compressFiles '["/tmp/opencode/dms-smoke/photo.jpg"]' 512000` → `photo-compressed.jpg` under target.
- `dms ipc call launcher openQuery '!shrink /tmp/opencode/dms-smoke/signed.pdf'` → four presets; choose one → warning → auto-reopened `!shrink continue` → no output until confirm.
- Click the pill → popout → pick file → compression; drag a file onto the pill (manual, user-visible check).
- `dms ipc call bicShrinkDaemon compressFiles '["/tmp/opencode/dms-smoke/encrypted.pdf"]' 512000` → no output.

- [ ] **Step 10: Commit**

```bash
git add integrations/dms/bic-shrink
git commit -m "feat(dms): convert plugin to composite with drop, picker, and daemon IPC"
```

---

### Task 3: Open With entries and installer

**Files:**
- Create: `integrations/dms/bic-shrink/open-with.py`
- Create: `integrations/dms/bic-shrink/desktop/bic-compress-500k.desktop` (and `1m`, `2m`)
- Modify: `integrations/dms/bic-shrink/install.sh`
- Modify: `integrations/dms/bic-shrink/README.md`
- Modify: `integrations/dms/bic-shrink/tests/check_manifest.py`

**Interfaces:**
- Consumes: Task 2's IPC target `bicShrinkDaemon.compressFiles(pathsJson: string, targetBytes: int)`.
- Produces: three XDG Open With entries; `open-with.py <targetBytes> <path>...`.

- [ ] **Step 1: Write the failing wrapper/install check**

Append to `tests/check_manifest.py`:

```python
wrapper = root / "open-with.py"
assert wrapper.is_file(), wrapper
for name in ("bic-compress-500k.desktop", "bic-compress-1m.desktop", "bic-compress-2m.desktop"):
    text = (root / "desktop" / name).read_text()
    assert "Exec=" in text and "%F" in text, name
    assert "MimeType=" in text and "application/pdf" in text, name
    assert "Terminal=false" in text, name
installer = (root / "install.sh").read_text()
assert "bic-compress-500k.desktop" in installer, installer
```

- [ ] **Step 2: Run the check to verify it fails**

Run: `python3 integrations/dms/bic-shrink/tests/check_manifest.py`
Expected: FAIL — `open-with.py` missing.

- [ ] **Step 3: Write `open-with.py`**

Signature: `python3 open-with.py <targetBytes> <path>...`. Use `json.dumps(sys.argv[2:])` and `subprocess.run(["dms", "ipc", "call", "bicShrinkDaemon", "compressFiles", paths_json, sys.argv[1]], check=False)`. No shell, no string interpolation of paths. Print the daemon's stdout and exit with its return code.

- [ ] **Step 4: Write the three `.desktop` files**

Each has `[Desktop Entry]`, `Type=Application`, distinct `Name` (`Built-in Compress — 500 KB`, `… 1 MB`, `… 2 MB`), `Exec=<installed-dir>/open-with.py <bytes> %F`, `MimeType=application/pdf;image/jpeg;image/png;image/webp;`, `Terminal=false`, `NoDisplay=false`, and a stable `Icon=compress`. The installer substitutes the absolute installed path into `Exec` at install time.

- [ ] **Step 5: Update `install.sh` and `README.md`**

`install.sh`: after copying the plugin, install the wrapper and generated `.desktop` files into `~/.local/share/applications`, make the wrapper executable, and print `dms ipc call plugin-scan rescan` + `dms ipc call plugins enable bicShrink` for the type change. `README.md`: add the three Open With gestures, the drag gesture, the picker gesture, and note that named Open With targets override `defaultTarget`.

- [ ] **Step 6: Verify and commit**

```bash
python3 integrations/dms/bic-shrink/tests/check_manifest.py
bash integrations/dms/bic-shrink/install.sh
python3 integrations/dms/bic-shrink/open-with.py 512000 /tmp/opencode/dms-smoke/cjk-📄-name.png
ls -l /tmp/opencode/dms-smoke/*compressed*
git add integrations/dms/bic-shrink
git commit -m "feat(dms): add Open With entries and safe path wrapper"
```

Expected: check passes; wrapper produces a `-compressed` file from the Unicode filename; no output for encrypted input (repeat with that fixture).

---

## Self-Review

**Spec coverage:** engine → Task 1; composite manifest/widget/daemon/launcher/settings → Task 2; Open With/wrapper/install/docs → Task 3. Zero-typing gestures, shared brain, pre-flight gate, local-only constraint, and confirmation-by-click are all assigned. No spec section unassigned.

**Step scan:** every step is one write, one command with pass/fail expectation, or one commit. The engine test carries the exact host contract; the QML surfaces are pinned by property names and API signatures rather than transcribed bodies.

**Type consistency:** `Engine.createEngine(host)` host keys match across Tasks 1–2; `compressFiles(pathsJson, targetBytes)` matches Task 3's wrapper call; `pendingWarning` is the single global key in both engine and widget; `!shrink continue` is preserved by Task 2.

**Review Focus:** signed via Open With/drop → Tasks 1/2/3; encrypted → Tasks 1/2/3; spaces/emoji/multi-file → Tasks 1/3; partial batch → Task 1; composite enable → Task 2.

**Proportion:** the plan specifies interfaces, exact values, and verification commands; it does not transcribe the QML bodies or the engine algorithm.
