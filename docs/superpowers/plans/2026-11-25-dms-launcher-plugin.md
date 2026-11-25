# DMS Launcher Plugin Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a local-only Dux Shell (DMS) launcher plugin that compresses one PDF/image to a byte target through the existing `bic` binary, with pre-flight warnings before any output is written.

**Architecture:** Three independent layers. First, a small `bic probe --json` CLI surface reuses `bic_core::probe` so the plugin can detect signed/encrypted/animated inputs before starting a job. Second, a pure JavaScript parser module owns query grammar and report/probe-to-message mapping, tested with QtTest without DMS. Third, a launcher plugin (`QtObject`) wires `Proc.runCommand` argv calls, `ToastService`, and settings to those pure functions. No Rust core change and no network access at any layer.

**Tech Stack:** Rust 2021 / clap / serde_json (CLI); QML + Quickshell / DMS 2.1 plugin API; JavaScript module imported by QML; QtTest via `qmltestrunner`; Python 3 for manifest validation.

**Spec:** `docs/superpowers/specs/2026-11-25-dms-launcher-plugin-design.md`

## Global Constraints

- Everything runs on the user's machine. No server, no uploads. `plugin.json` permissions are exactly `process`, `settings_read`, `settings_write`; **never** `network`.
- Plugin id `bicShrink`, trigger `!shrink`, `"type": "launcher"`, `"requires_dms": ">=2.1.0"`. Install directory `~/.config/dms/plugins/bicShrink`.
- Preset targets: 500 KB = **512000**, 1 MB = **1048576**, 2 MB = **2097152** bytes. Engine floor: **10000** bytes; targets below it exit 2.
- Compress invocation: `bic compress --target <bytes> --json [--policy ...] [--allow-lower-quality] [--out-dir DIR] -- <path>`. Probe invocation: `bic probe --json -- <path>`.
- Compress exit codes: 0 all reached, 1 partial, 2 usage, 3 nothing produced with hard failure, 4 nothing produced and all unreachable. Probe exit codes: 0 probed, 2 unreadable/unprobed.
- `JobReport` schema is 1; probe JSON schema is 1. `kind` values: `jpeg | png | webp | pdf | unsupported`.
- All external commands use **argv arrays**; the input path is always the single final element after `--`. No `sh -c`, no string interpolation of paths, no globbing, no `~` expansion outside the parser's one documented rule.
- Pre-flight gate: when probe reports `signed`, `encrypted`, or `animated`, no `compress` process may start until the user executes the `continue:` confirmation item. Encrypted is a hard stop.
- Never overwrite an input. The engine's `-compressed` naming and atomic write are the only writer.
- Repository invariants: `cargo fmt --all -- --check` exits 0 and `cargo test --workspace` exits 0. `bic-core` stays wasm-clean; this plan only touches `bic-cli`.
- Commit after every task. Commit subjects: `feat(probe): ...`, `feat(dms): ...`.

## Review Focus

These are the input classes whose failure would be most damaging and are easy to miss in a happy-path test. Each is pinned in the owning task.

1. **A digitally signed PDF** — no `-compressed.pdf` may exist until the user explicitly confirms after the pre-flight warning. Pinned in Task 1 (probe reports `signed: true`) and Task 3 (manual smoke: no output before confirmation).
2. **An encrypted PDF** — refused at pre-flight, with no `compress` call at all. Pinned in Task 1 and Task 2 (`probeWarnings` maps `encrypted`).
3. **A path with spaces, CJK/emoji characters, or a leading `~`** — must arrive as one unchanged argv element after `--`. Pinned in Task 2 (`parseQuery`, `parseAction`) and Task 3 (fake-bic argv check + manual smoke with `cjk-📄-name.png`).
4. **An unreachable target (exit 4)** — must report `min_achievable_bytes` and never be described as success. Pinned in Task 2 (`formatReport`).
5. **An animated WebP** — refused at pre-flight, never silently compressed to its first frame. Pinned in Task 1 (`animated: true`) and Task 2 (`probeWarnings`).

---

### Task 1: `bic probe --json` CLI subcommand

**Files:**
- Modify: `crates/bic-cli/src/main.rs`
- Test: `crates/bic-cli/tests/probe.rs` (new)

**Interfaces:**
- Consumes: `bic_core::probe::probe(&Path) -> anyhow::Result<Probe>`, `bic_core::probe::Kind`, `bic_ipc::SCHEMA`.
- Produces: `bic probe --json -- <path>` printing the schema-1 probe object and exiting 0; exit 2 on read/probe failure. Fields: `schema`, `input`, `kind`, `width`, `height`, `pages`, `encrypted`, `signed`, `animated`.

- [ ] **Step 1: Write the failing integration test**

Create `crates/bic-cli/tests/probe.rs`:

```rust
use std::path::{Path, PathBuf};
use std::process::Command;

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus").join(name)
}

fn probe(name: &str) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["probe", "--json", "--"])
        .arg(corpus(name))
        .output()
        .unwrap();
    let code = out.status.code().unwrap();
    let json = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{name}: bad JSON: {e}; stderr={}", String::from_utf8_lossy(&out.stderr)));
    (code, json)
}

#[test]
fn probe_reports_signature_encryption_and_animation() {
    let (code, v) = probe("signed.pdf");
    assert_eq!(code, 0);
    assert_eq!(v["schema"], 1);
    assert_eq!(v["kind"], "pdf");
    assert_eq!(v["signed"], true);
    assert_eq!(v["encrypted"], false);
    assert!(v["pages"].as_u64().unwrap() >= 1);

    let (_, v) = probe("encrypted.pdf");
    assert_eq!(v["encrypted"], true);

    let (_, v) = probe("anim.webp");
    assert_eq!(v["animated"], true);

    let (_, v) = probe("photo.jpg");
    assert_eq!(v["signed"], false);
    assert_eq!(v["encrypted"], false);
    assert_eq!(v["animated"], false);
    assert_eq!(v["kind"], "jpeg");
}

#[test]
fn probe_of_missing_path_exits_two_without_json() {
    let out = Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["probe", "--json", "--"])
        .arg(corpus("does-not-exist.bin"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}
```

Add `serde_json = "1"` and `tempfile = "3"` to `[dev-dependencies]` of `crates/bic-cli/Cargo.toml` only if not already present.

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p bic-cli --test probe`
Expected: FAIL — `error: unrecognized subcommand 'probe'`.

- [ ] **Step 3: Implement the subcommand in `crates/bic-cli/src/main.rs`**

- Add `Probe(ProbeArgs)` to `enum Command`.
- Define `#[derive(Debug, Args)] struct ProbeArgs { #[arg(long, action = ArgAction::SetTrue)] json: bool, #[arg(last = true, required = true, value_name = "PATH")] paths: Vec<PathBuf> }`.
- Define `#[derive(Serialize)] struct ProbeReport<'a> { schema: u32, input: &'a str, kind: &'static str, width: u32, height: u32, pages: Option<u32>, encrypted: bool, signed: bool, animated: bool }`.
- Define `fn kind_str(kind: Kind) -> &'static str` mapping `Jpeg| Png| WebP| Pdf| Unsupported` to `jpeg| png| webp| pdf| unsupported`.
- Define `fn probe(args: ProbeArgs) -> Result<i32>`: reject `paths.len() != 1` with `bail!`; call `bic_core::probe::probe(&args.paths[0])`, mapping errors to `anyhow!` so `main` returns exit 2; print `serde_json::to_string(&report)?` when `args.json`, otherwise a one-line human summary; return `Ok(0)`.
- Route `Command::Probe(args)` in `main()` through the same `Err(_) => 2` branch as the other subcommands.

- [ ] **Step 4: Run the test to verify it passes**

Run: `cargo test -p bic-cli --test probe`
Expected: PASS — 2 tests.

- [ ] **Step 5: Full verification and commit**

Run: `cargo fmt --all -- --check && cargo test --workspace`
Expected: both exit 0; no previously passing test regresses.

```bash
git add crates/bic-cli/src/main.rs crates/bic-cli/Cargo.toml crates/bic-cli/tests/probe.rs
git commit -m "feat(probe): add local JSON probe subcommand for pre-flight warnings"
```

---

### Task 2: Pure query parser and report mapping

**Files:**
- Create: `integrations/dms/bic-shrink/parser.js`
- Create: `integrations/dms/bic-shrink/tests/tst_parser.qml`

**Interfaces:**
- Consumes: CLI target grammar (`500k`, `1,5m`, `2mb`, bare bytes; KiB/MiB multiples; floor 10000), probe JSON from Task 1, `JobReport` shape and exit codes.
- Produces (all pure functions imported by QML as `Parser`):
  - `parseTargetToken(token: string) -> number|null`
  - `expandTilde(path: string, home: string) -> string`
  - `parseQuery(query: string, home: string, lastCustomTarget: string) -> object`
    - `{kind:"hint", message}` · `{kind:"error", message}` · `{kind:"presets", path, items:[{label, action, targetBytes}]}` · `{kind:"direct", path, targetBytes, action}`
  - `makeAction(prefix: string, targetBytes: number, path: string) -> string`
  - `parseAction(action: string) -> {prefix, targetBytes, path}|null`
  - `probeWarnings(probeObject) -> string[]`
  - `reportWarnings(report) -> string[]`
  - `warningText(warning: string) -> string`
  - `formatReport(report, exitCode: number) -> {title, message}`

- [ ] **Step 1: Write the failing QtTest suite**

Create `integrations/dms/bic-shrink/tests/tst_parser.qml`:

```qml
import QtTest
import "../parser.js" as Parser

TestCase {
    name: "Parser"

    function test_presets_from_bare_path() {
        var r = Parser.parseQuery("/home/me/transcript.pdf", "/home/me", "1 MB");
        compare(r.kind, "presets");
        compare(r.path, "/home/me/transcript.pdf");
        compare(r.items.length, 4);
        compare(r.items[0].targetBytes, 512000);
        compare(r.items[1].targetBytes, 1048576);
        compare(r.items[2].targetBytes, 2097152);
        compare(r.items[3].targetBytes, 1048576);
    }

    function test_direct_target_and_decimal_comma() {
        var r = Parser.parseQuery("1,5m /home/me/a b-📄.pdf", "/home/me", "1 MB");
        compare(r.kind, "direct");
        compare(r.targetBytes, 1572864);
        compare(r.path, "/home/me/a b-📄.pdf");
        verify(Parser.parseTargetToken("500 KB") === 512000);
        verify(Parser.parseTargetToken("banana") === null);
    }

    function test_tilde_and_relative_path() {
        compare(Parser.expandTilde("~/x.pdf", "/home/me"), "/home/me/x.pdf");
        compare(Parser.parseQuery("x.pdf", "/home/me", "1 MB").kind, "error");
        compare(Parser.parseQuery("500k", "/home/me", "1 MB").kind, "error");
        compare(Parser.parseQuery("", "/home/me", "1 MB").kind, "hint");
    }

    function test_action_round_trip_keeps_colons_and_unicode() {
        var a = Parser.makeAction("shrink", 512000, "/tmp/a:b-cjk-📄.pdf");
        compare(a, "shrink:512000:/tmp/a:b-cjk-📄.pdf");
        var p = Parser.parseAction(a);
        compare(p.prefix, "shrink");
        compare(p.targetBytes, 512000);
        compare(p.path, "/tmp/a:b-cjk-📄.pdf");
    }

    function test_preflight_warning_mapping() {
        var w = Parser.probeWarnings({signed: true, encrypted: false, animated: true});
        compare(w.length, 2);
        compare(w[0], "signature_invalidated");
        compare(w[1], "animated_refused");
        verify(Parser.warningText("signature_invalidated").indexOf("signed") >= 0);
    }

    function test_unreachable_report_is_not_success() {
        var r = Parser.formatReport({files: [{min_achievable_bytes: 610000}]}, 4);
        compare(r.title, "Target unreachable");
        verify(r.message.indexOf("610000") >= 0);
        var ok = Parser.formatReport({files: [{out_bytes: 480000}]}, 0);
        compare(ok.title, "Compressed");
    }
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run (from the plugin directory; `parser.js` must be in its parent, matching the import path):

```bash
cd integrations/dms/bic-shrink
QT_QPA_PLATFORM=offscreen /usr/lib/qt6/bin/qmltestrunner -input tests
```

Expected: FAIL — `Script file ... parser.js unavailable` / functions undefined.

- [ ] **Step 3: Implement `parser.js`**

Write top-level JS functions with the exact signatures from Interfaces. Rules:
- `parseTargetToken`: strip whitespace, lowercase, accept suffixes `kb|mb|k|m` as binary multiples, comma as decimal separator, bare digits as bytes; return `null` for anything else or below 10000.
- `parseQuery`: trim; empty → hint; split first whitespace token; if `parseTargetToken(token)` is non-null, the remainder is one path and kind is `direct`; else the entire remainder is the path and kind is `presets`; a remaining path that does not start with `/` or `~` → error; a target token with empty remainder → error. Expand `~` with `expandTilde`. Preset labels exactly `To 500 KB`, `To 1 MB`, `To 2 MB`, `Custom… (<lastCustomTarget>)`; actions built with `makeAction("shrink", ...)`.
- `parseAction`: split on the first two `:` only, return `null` on missing parts; `targetBytes` coerced to a number.
- `probeWarnings`: in order `signature_invalidated`, `encrypted`, `animated_refused` when `signed`, `encrypted`, `animated` are truthy.
- `reportWarnings`: return `report.files[0].warnings` or `[]`.
- `warningText`: one readable sentence per warning; the signature text must contain the word "signed".
- `formatReport`: exit 0 → `{title:"Compressed", message:"<out_bytes> bytes"}`; 1 → `{title:"Over target", ...}`; 2 → `{title:"Configuration error", ...}`; 3 → `{title:"Compression failed", ...}`; 4 → `{title:"Target unreachable", message:"Closest achievable: <min_achievable_bytes> bytes"}`; anything else → `{title:"Compression interrupted", ...}`.

- [ ] **Step 4: Run the test to verify it passes**

Run the Step 2 command.
Expected: PASS — `Totals: 8 passed, 0 failed`.

- [ ] **Step 5: Commit**

```bash
git add integrations/dms/bic-shrink/parser.js integrations/dms/bic-shrink/tests/tst_parser.qml
git commit -m "feat(dms): add pure launcher query and report parser"
```

---

### Task 3: Launcher plugin surfaces, install script, and docs

**Files:**
- Create: `integrations/dms/bic-shrink/plugin.json`
- Create: `integrations/dms/bic-shrink/Launcher.qml`
- Create: `integrations/dms/bic-shrink/Settings.qml`
- Create: `integrations/dms/bic-shrink/StartupCheck.qml`
- Create: `integrations/dms/bic-shrink/tests/check_manifest.py`
- Create: `integrations/dms/bic-shrink/install.sh`
- Create: `integrations/dms/bic-shrink/README.md`

**Interfaces:**
- Consumes: Task 1's `bic probe --json -- <path>` and `bic compress ... -- <path>` contracts; Task 2's `Parser.*` functions; DMS APIs `Proc.runCommand`, `ToastService`, `Quickshell.execDetached`, `PluginSettings`, `pluginService.loadPluginData`, `itemsChanged`.
- Produces: an installable DMS launcher plugin. Action encodings consumed by `executeItem`: `shrink:<bytes>:<path>`, `continue:<bytes>:<path>`, `folder:<path>`, `error:<message>`, `hint:`.

- [ ] **Step 1: Write the failing manifest check**

Create `integrations/dms/bic-shrink/tests/check_manifest.py`:

```python
import json
from pathlib import Path

root = Path(__file__).resolve().parent.parent
m = json.loads((root / "plugin.json").read_text())
assert m["id"] == "bicShrink", m
assert m["type"] == "launcher", m
assert m["trigger"] == "!shrink", m
assert m["requires_dms"] == ">=2.1.0", m
assert "network" not in m["permissions"], m
assert set(m["permissions"]) == {"process", "settings_read", "settings_write"}, m
for field in ("component", "settings", "startupCheck"):
    assert (root / m[field]).is_file(), (field, m[field])
print("manifest ok")
```

- [ ] **Step 2: Run the check to verify it fails**

Run: `python3 integrations/dms/bic-shrink/tests/check_manifest.py`
Expected: FAIL — `FileNotFoundError: plugin.json`.

- [ ] **Step 3: Write `plugin.json`**

Exact fields: `id: "bicShrink"`, `name: "Built-in Compress"`, `description`, `version: "0.1.0"`, `author`, `icon: "compress"`, `type: "launcher"`, `trigger: "!shrink"`, `component: "./Launcher.qml"`, `settings: "./Settings.qml"`, `startupCheck: "./StartupCheck.qml"`, `dependencies: ["bic"]`, `requires_dms: ">=2.1.0"`, `permissions: ["process", "settings_read", "settings_write"]`.

- [ ] **Step 4: Write `StartupCheck.qml`**

A non-visual `QtObject` with `function check(done)` that calls `Proc.runCommand("bicShrink.depCheck", ["bic", "--version"], callback, 0, 15000)`. On exit 0 call `done(null)`; otherwise `done({title:"bic is required", details: "Install bic and put it on PATH: cargo install --path <repo>/crates/bic-cli"})`. Follow the arity rule: declare exactly one argument, never return a value.

- [ ] **Step 5: Write `Settings.qml`**

`PluginSettings` with `pluginId: "bicShrink"` and exactly five controls: `bicBinary` (StringSetting, default `bic`), `outDir` (StringSetting, default empty), `lastCustomTarget` (StringSetting, default `1 MB`), `policy` (SelectionSetting `auto|document|photo`, default `auto`), `allowLowerQuality` (ToggleSetting, default false).

- [ ] **Step 6: Write `Launcher.qml`**

Imports: `QtQuick`, `Quickshell`, `qs.Common`, `qs.Services`, and `import "../parser.js" as Parser`.

Root `QtObject` declaring `property var pluginService: null`, `property string pluginId: "bicShrink"`, `property bool busy: false`, `property var lastResult: null`, `property var homeDir: ""`, `signal itemsChanged`.

Implement:
- `Component.onCompleted`: read the five settings with `pluginService.loadPluginData(pluginId, key, default)`; read `homeDir` once with `Proc.runCommand("bicShrink.home", ["printenv", "HOME"], callback, 0, 5000)`.
- `getItems(query)`: call `Parser.parseQuery(query, root.homeDir, root.lastCustomTarget)`. For `hint`/`error`, return one item whose `action` is `error:<message>` / `hint:`. For `presets`/`direct`, return the parser's items. If `lastResult` exists, append the `Open folder` item with action `folder:<output>`. Return objects with `name`, `icon`, `comment`, `categories: ["Built-in Compress"]`.
- `executeItem(item)`: parse with `Parser.parseAction(item.action)`. Dispatch: `error`/`hint` → one `ToastService.showInfo`; `folder` → `Quickshell.execDetached(["xdg-open", path])`; `shrink` → run `startPreflight(targetBytes, path)`; `continue` → `runCompress(targetBytes, path)`.
- `startPreflight`: if `busy`, toast and return. Set `busy = true`; call `Proc.runCommand(null, [binary(), "probe", "--json", "--", path], callback, 0, 15000, root)`. In the callback, parse stdout and call `Parser.probeWarnings`. If `encrypted` is present, toast hard stop, clear `busy`, return. If any warnings remain, emit one result item with action `continue:<bytes>:<path>` and a `comment` built from `Parser.warningText`, call `itemsChanged` and `pluginService.requestLauncherUpdate(pluginId)` when available, clear `busy`, and **do not call compress**. If no warnings, call `runCompress` directly.
- `runCompress`: build argv `[binary(), "compress", "--target", String(targetBytes), "--json"]`, append `--policy <policy>` when non-auto, `--allow-lower-quality` when enabled, `--out-dir <dir>` when set, then `"--"` and `path`. Call `Proc.runCommand(null, argv, callback, 0, 120000, root)`. Show `ToastService.showInfo("Compressing", name)` before the call. In the callback: clear `busy`; on 124/interpreter failure show `formatReport`-style interrupted message; otherwise `JSON.parse(stdout)`, apply `Parser.formatReport(report, exitCode)` and `Parser.reportWarnings(report)`; set `lastResult` from `report.files[0]`; emit `itemsChanged`; use `ToastService.showError` for exits 2/3/4 and `showInfo` for 0/1.
- Keep `busy` set across the probe→compress handoff for the no-warning path; never build a command string.

- [ ] **Step 7: Run the manifest check and syntax checks**

Run:

```bash
python3 integrations/dms/bic-shrink/tests/check_manifest.py
/usr/lib/qt6/bin/qmllint integrations/dms/bic-shrink/Launcher.qml \
  integrations/dms/bic-shrink/Settings.qml integrations/dms/bic-shrink/StartupCheck.qml
```

Expected: `manifest ok`; no `Syntax error` lines. Unresolved `qs.*` import warnings are acceptable without a DMS checkout.

- [ ] **Step 8: Write `install.sh` and `README.md`**

`install.sh`: resolve the script directory, create `~/.config/dms/plugins/bicShrink`, copy `plugin.json`, `Launcher.qml`, `Settings.qml`, `StartupCheck.qml`, `parser.js` there, and print the enable/reload instructions. Warn when `command -v bic` fails.

`README.md`: two-step install (`cargo install --path crates/bic-cli`, then the script), usage (`!shrink /path`, `!shrink 500k /path`, `!shrink 1,5m /path`), the three presets, pre-flight warning behaviour, exit-code meanings, and a note that paths must be absolute or start with `~`.

- [ ] **Step 9: Manual smoke test on a DMS session**

```bash
git clone --recurse-submodules https://github.com/duxlabs-dev/dux-shell.git /tmp/dux-shell  # if not installed
bash integrations/dms/bic-shrink/install.sh
dms restart
```

In the launcher, verify each case and record the result:
- `!shrink ~/corpus/photo.jpg` → four presets; choosing 500k produces `photo-compressed.jpg` under target.
- `!shrink 500k ~/corpus/scanned.pdf` → direct compress, all 12 pages preserved.
- `!shrink ~/corpus/signed.pdf` → warning item appears; **no output file exists** until `continue:` is executed.
- `!shrink ~/corpus/encrypted.pdf` → hard stop at probe; no compress call, no output.
- `!shrink ~/corpus/anim.webp` → `animated_refused` at pre-flight; no output.
- `!shrink ~/corpus/tiny.png` with a 10kb target → exit 4 message contains `min_achievable_bytes`.
- `!shrink ~/corpus/cjk-📄-name.png` → path unchanged in argv (use a fake `bic` that logs argv to confirm).
- Disable `bic` from PATH and re-enable the plugin → dependency toast blocks activation.

- [ ] **Step 10: Commit**

```bash
git add integrations/dms/bic-shrink
git commit -m "feat(dms): add local launcher plugin with pre-flight warnings"
```

---

## Self-Review

**Spec coverage:** probe contract → Task 1; query grammar, warning mapping, exit-code/report mapping → Task 2; pre-flight gate, argv construction, settings, startup check, install, distribution → Task 3. No spec section is unassigned. Non-goals (batch, widget/daemon surfaces, config.toml, conversion, network) are intentionally absent.

**Step scan:** each step is one write, one command with a pass/fail expectation, or one commit. Task 3 Step 6 is the largest step because the QML component is one file with one responsibility; its argv and dispatch rules are pinned so no design choice remains.

**Type consistency:** `Parser.parseQuery` return kinds (`hint|error|presets|direct`) match `executeItem` dispatch; action prefixes (`shrink|continue|folder|error|hint`) match `parseAction` output; probe field names match Task 1's JSON; `bicShrink` plugin id is identical in manifest, settings, startup check, and state lookups.

**Review Focus:** signed PDF → Tasks 1/3; encrypted → Tasks 1/2/3; path with spaces/Unicode/tilde → Tasks 2/3; exit 4 → Task 2; animated WebP → Tasks 1/2/3. All five pinned.

**Proportion:** the plan specifies interfaces, exact values and verification commands; it does not transcribe the QML bodies or the Rust function bodies.
