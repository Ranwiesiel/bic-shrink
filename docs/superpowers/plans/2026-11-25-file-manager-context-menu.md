# File Manager Context Menu Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give users a real right-click submenu — Compress with Built-in → To 500 KB / 1 MB / 2 MB — in both Dolphin and Nautilus, with no typed command and no Open With step.

**Architecture:** Two thin file-manager adapters reuse the existing `open-with.py` wrapper, which forwards paths as a JSON argv payload to `bicShrinkDaemon.compressFiles`. Dolphin gets a KIO `.desktop` service menu; Nautilus gets a `Nautilus.MenuProvider` Python extension. A shared installer substitutes the absolute wrapper path into both templates and registers them. No Rust, QML, or plugin-manifest changes.

**Tech Stack:** KIO service menus (`.desktop`, `X-KDE-Submenu`), `nautilus-python 4.2.0` / Nautilus 51.2, Python 3 + Gio, existing `bic` CLI.

**Spec:** `docs/superpowers/specs/2026-11-25-dolphin-context-menu-design.md`

## Global Constraints

- Targets stay **512000 / 1048576 / 2097152** bytes. Minimum remains 10000 bytes.
- Real right-click submenu, not Open With, in Dolphin 26.08.3 and Nautilus 51.2 + nautilus-python 4.2.0. Both are installed; no new package may be required.
- Reuse `integrations/dms/bic-shrink/open-with.py` unchanged. All launches are argv arrays; no shell strings, no network permission.
- Templates ship placeholders (`@PLUGIN_DIR@` / `@WRAPPER@`); `install.sh` substitutes absolute paths and escapes sed metacharacters including `#`, `"`, `&`, `\`.
- Installer destinations: `~/.local/share/kio/servicemenus/bic-compress.desktop` and `~/.local/share/nautilus-python/extensions/bic_compress.py` (XDG_DATA_HOME respected).
- `get_file_items` must do no I/O beyond cheap URI/MIME checks; launch detached `Gio.Subprocess` so no zombie is parented to Nautilus.
- Verification: `python3 tests/check_manifest.py` and `python3 -m unittest discover -s tests -p 'test_*.py'` green; `cargo test --workspace` unchanged/green; live right-click check in both file managers.
- Commit after each task. Commit subjects: `feat(fileman): ...`.

## Review Focus

1. **A filename with spaces, Unicode, colon, `#` or `&`** — must reach `bic` as one argv element after `--`, not split or shell-interpreted. Pinned in Task 1 (manifest/installer assertions) and Task 2 (fake-Gio argv test).
2. **A signed or encrypted PDF selected from the context menu** — pre-flight gate must still run; no output before confirmation. Inherited from the shared wrapper; verified in Task 2 smoke via IPC path.
3. **Nautilus 4.x vs 3.x `get_file_items` signature** — implementation must use `files = args[-1]` so a window argument in older hosts cannot be mistaken for files. Pinned in Task 2 test.
4. **Unsupported files in a multi-selection** — extension must filter to supported local MIME types and return no menu for a selection containing directories/unsupported files. Pinned in Task 2 test.
5. **Installer path containing spaces or sed metacharacters** — substituted `Exec`/wrapper path must remain quoted and valid. Pinned in Task 1 (generated-file check) and Task 2 install smoke.

---

### Task 1: Dolphin KIO service menu

**Files:**
- Create: `integrations/dms/bic-shrink/dolphin/bic-compress.desktop`
- Modify: `integrations/dms/bic-shrink/install.sh`
- Modify: `integrations/dms/bic-shrink/tests/check_manifest.py`
- Modify: `integrations/dms/bic-shrink/README.md`

**Interfaces:**
- Consumes: `open-with.py <targetBytes> <path>...` from the existing plugin.
- Produces: `~/.local/share/kio/servicemenus/bic-compress.desktop` with three actions; installer registers it and calls `kbuildsycoca6` when available.

- [ ] **Step 1: Write the failing manifest assertions**

Append to `tests/check_manifest.py`:

```python
svc = root / "dolphin" / "bic-compress.desktop"
text = svc.read_text()
assert "ServiceTypes=KonqPopupMenu/Plugin" in text, svc
assert "X-KDE-Submenu=Compress with Built-in" in text, svc
assert "Actions=to500k;to1m;to2m;" in text, svc
for action in ("to500k", "to1m", "to2m"):
    assert f"[Desktop Action {action}]" in text, action
assert 'Exec="@PLUGIN_DIR@/open-with.py"' in text and "%F" in text, svc
assert "kbuildsycoca6" in (root / "install.sh").read_text()
```

- [ ] **Step 2: Run the check to verify it fails**

Run: `python3 integrations/dms/bic-shrink/tests/check_manifest.py`
Expected: FAIL — `dolphin/bic-compress.desktop` missing.

- [ ] **Step 3: Write the service menu**

Create the file with `[Desktop Entry]`: `ServiceTypes=KonqPopupMenu/Plugin`,
`Type=Service`, `Actions=to500k;to1m;to2m;`,
`X-KDE-Submenu=Compress with Built-in`,
`MimeType=application/pdf;image/jpeg;image/png;image/webp;`, `Icon=compress`,
`X-KDE-Priority=TopLevel`. Three `[Desktop Action …]` sections with `Name=To 500
KB|1 MB|2 MB` and
`Exec="@PLUGIN_DIR@/open-with.py" <512000|1048576|2097152> %F`.

- [ ] **Step 4: Extend `install.sh`**

After the XDG `.desktop` loop: validate the new template exists, create
`$data_root/kio/servicemenus`, substitute `@PLUGIN_DIR@` with the already-escaped
target path, and run `kbuildsycoca6` when present. Print the installed path.

- [ ] **Step 5: Update README**

Add a "Dolphin" subsection under context menu usage: right-click → Compress with
Built-in → target. Note it works in KDE applications and that Open With remains
the cross-file-manager fallback.

- [ ] **Step 6: Verify and commit**

```bash
python3 integrations/dms/bic-shrink/tests/check_manifest.py
bash integrations/dms/bic-shrink/install.sh
head -10 ~/.local/share/kio/servicemenus/bic-compress.desktop
git add integrations/dms/bic-shrink
git commit -m "feat(fileman): add Dolphin compress-with-built-in service menu"
```

Expected: manifest ok; installed file contains the absolute quoted wrapper path.

---

### Task 2: Nautilus extension

**Files:**
- Create: `integrations/dms/bic-shrink/nautilus/bic_compress.py`
- Create: `integrations/dms/bic-shrink/tests/test_nautilus_extension.py`
- Modify: `integrations/dms/bic-shrink/install.sh`
- Modify: `integrations/dms/bic-shrink/tests/check_manifest.py`
- Modify: `integrations/dms/bic-shrink/README.md`

**Interfaces:**
- Consumes: same `open-with.py` wrapper; `Nautilus.MenuProvider`, `Nautilus.Menu`, `Nautilus.MenuItem`, `Gio.Subprocess.new`, `Gio.SubprocessFlags.DETACHED`, `GObject.GObject`.
- Produces: `BicCompressExtension.get_file_items(self, *args)` returning one menu item with a three-item submenu; activation launches the wrapper with `[WRAPPER, bytes, ...paths]`.

- [ ] **Step 1: Write the failing fake-Gio unit test**

Create `tests/test_nautilus_extension.py` with stub modules injected into
`sys.modules` before importing the extension from a temp copy whose
`@WRAPPER@` placeholder is replaced with `"/opt/bic/open-with.py"`. Assertions:

```python
class TestNautilusExtension(unittest.TestCase):
    def test_menu_has_three_targets(self):
        items = ext.get_file_items([fake_file("/tmp/a.pdf", "application/pdf")])
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0].label, "Compress with Built-in")
        self.assertEqual([i.label for i in items[0].submenu.items],
                         ["To 500 KB", "To 1 MB", "To 2 MB"])

    def test_rejects_unsupported_and_directories(self):
        self.assertEqual(ext.get_file_items([fake_file("/tmp", "inode/directory", is_dir=True)]), ())
        self.assertEqual(ext.get_file_items([fake_file("/tmp/a.txt", "text/plain")]), ())

    def test_activate_passes_paths_as_argv(self):
        files = [fake_file("/tmp/a b-📄.pdf", "application/pdf"),
                 fake_file("/tmp/c:d.png", "image/png")]
        menu = ext.get_file_items(files)[0]
        menu.submenu.items[0].activate()
        self.assertEqual(fake_gio.calls,
                         [["/opt/bic/open-with.py", "512000",
                           "/tmp/a b-📄.pdf", "/tmp/c:d.png"]])

    def test_window_argument_is_ignored(self):
        files = [fake_file("/tmp/a.pdf", "application/pdf")]
        self.assertEqual(len(ext.get_file_items("window", files)), 1)
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `python3 -m unittest discover -s integrations/dms/bic-shrink/tests -p 'test_*.py' -v`
Expected: FAIL — extension module missing.

- [ ] **Step 3: Implement `bic_compress.py`**

Top-level `WRAPPER = "@WRAPPER@"`, `SUPPORTED = {"application/pdf", "image/jpeg", "image/png", "image/webp"}`, and
`class BicCompressExtension(GObject.GObject, Nautilus.MenuProvider)` with:
- `get_file_items(self, *args)`: `files = args[-1]`; return `()` when empty or when any file is a directory, non-local, or has an unsupported MIME type; otherwise return one `Nautilus.MenuItem(name=..., label="Compress with Built-in")` whose `Nautilus.Menu` submenu holds three items labelled as in Task 1, each connected to `_on_activate` with `(bytes, paths)`.
- `_on_activate(self, _item, target_bytes, paths)`: `Gio.Subprocess.new([WRAPPER, str(target_bytes)] + paths, Gio.SubprocessFlags.DETACHED)`; no wait call. No filesystem I/O in `get_file_items`.

- [ ] **Step 4: Extend the installer and manifest check**

Installer: validate `nautilus/bic_compress.py`, create
`$data_root/nautilus-python/extensions`, substitute `@WRAPPER@` with the escaped
absolute wrapper path, and print `nautilus -q` as the restart hint. Manifest
check: assert the extension file exists, contains `@WRAPPER@`, `MenuProvider`,
`get_file_items`, and that `install.sh` references the destination.

- [ ] **Step 5: Verify and commit**

```bash
python3 integrations/dms/bic-shrink/tests/check_manifest.py
python3 -m unittest discover -s integrations/dms/bic-shrink/tests -p 'test_*.py' -v
bash integrations/dms/bic-shrink/install.sh
grep -n 'WRAPPER\|def get_file_items' ~/.local/share/nautilus-python/extensions/bic_compress.py
git add integrations/dms/bic-shrink
git commit -m "feat(fileman): add Nautilus context-menu extension"
```

Expected: manifest ok, 4+ unittests pass, installed file has the absolute wrapper path.

- [ ] **Step 6: Live smoke in both file managers**

Open a folder containing `corpus/signed.pdf` in Dolphin and Nautilus and confirm
the submenu appears; choose To 500 KB and verify a `-compressed.pdf` appears
only after the pre-flight confirmation. Restart Nautilus with `nautilus -q` after
installation if the menu does not appear.

---

## Self-Review

**Spec coverage:** Dolphin submenu → Task 1; Nautilus submenu → Task 2; shared wrapper/reuse, local-only, no new dependencies, installer, docs, and review focus items are assigned. No spec section unassigned.

**Step scan:** each step is one write, one command with expected result, or one commit. Task 2's test code pins the exact labels, argv, and signature behavior; the implementation step leaves the class body to the builder.

**Type consistency:** action labels and byte values match between Task 1 and Task 2; both pass the same `[wrapper, bytes, ...paths]` argv; placeholders are `@PLUGIN_DIR@` for desktop files and `@WRAPPER@` for the Python extension.

**Review Focus:** spaces/Unicode/ `#`/`&` → Tasks 1/2; signed/encrypted gate → Task 2 smoke; Nautilus 4.x signature → Task 2 test; unsupported selection → Task 2 test; installer escaping → Task 1 check and Task 2 install smoke.

**Proportion:** the plan specifies interfaces and exact assertions; it does not transcribe the extension body or the service menu in full.
