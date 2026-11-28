# Dolphin context menu — short design

**Status:** Draft for review
**Date:** 2026-11-28
**Scope:** Small-to-medium change; design only until approved. Covers both the Dolphin service menu and the Nautilus extension (the user installed `nautilus-python 4.2.0` after the first draft).

## Intent

The user wants the same right-click experience as Windows: right-click a PDF/image
in a file manager, see **Compress with Built-in → To 500 KB / 1 MB / 2 MB**, and
get a compressed copy without typing a command or choosing "Open With".
Dolphin 26.08.3 is installed on the target machine and supports KIO service menus,
including `X-KDE-Submenu`, so this can be done without any DMS API change.

## Approaches

1. **KIO service menu (chosen)** — one `.desktop` file under
   `~/.local/share/kio/servicemenus/`. Gives a real right-click submenu in
   Dolphin, reuses the existing `open-with.py` → `bicShrinkDaemon.compressFiles`
   path, and needs no extra package.
2. **Nautilus extension (also chosen)** — now viable: `nautilus-python 4.2.0`
   is installed on the target machine. A `Nautilus.MenuProvider` gives the same
   real right-click submenu, as originally planned in spec §9.4. Costs one
   Python file plus a fake-module unit test.
3. **More Open With entries** — already shipped; universal across file managers
   but not the requested context-menu shape. Kept as fallback.

## Decisions

- New file: `integrations/dms/bic-shrink/dolphin/bic-compress.desktop`.
  `ServiceTypes=KonqPopupMenu/Plugin`, `Type=Service`,
  `Actions=to500k;to1m;to2m`, `X-KDE-Submenu=Compress with Built-in`, MIME types
  `application/pdf;image/jpeg;image/png;image/webp;`.
  Each `[Desktop Action …]` has `Exec=<absolute wrapper> <bytes> %F`,
  `Name=To 500 KB|1 MB|2 MB`, and `Icon=compress`.
- `install.sh` copies it to `~/.local/share/kio/servicemenus/`, substitutes the
  installed `open-with.py` absolute path, and runs `kbuildsycoca6` when present.
- `tests/check_manifest.py` asserts the service-menu file, its three actions,
  `%F`, the submenu key, and the installer reference.

**Nautilus:** new file
`integrations/dms/bic-shrink/nautilus/bic_compress.py`, installed to
`~/.local/share/nautilus-python/extensions/bic_compress.py`. It defines
`BicCompressExtension(GObject.GObject, Nautilus.MenuProvider)` with
`get_file_items(self, *args)` (files = `args[-1]` for Nautilus 4.x), filtering to
local regular files with supported MIME types. It returns one
`Nautilus.MenuItem` labelled "Compress with Built-in" with a `Nautilus.Menu`
submenu of the same three targets. Each `activate` callback launches
`Gio.Subprocess.new([wrapper, bytes, ...paths], Gio.SubprocessFlags.DETACHED)`
so no zombie is left under Nautilus. No I/O in `get_file_items` beyond URI/MIME
checks. The installer substitutes the absolute wrapper path via an
`@WRAPPER@` placeholder and prints the `nautilus -q` restart hint.
- `tests/test_nautilus_extension.py` stubs `gi.repository` and asserts the menu
  structure, filtering, and exact argv for spaces/Unicode/multiple files.

No Rust, QML, or plugin-manifest changes. The three target byte values stay
**512000 / 1048576 / 2097152**. All commands remain local argv arrays; no
network permission is added. Non-goals: Custom target in the context menu
(still launcher-only) and DMS File Manager (its context menu is hard-coded).

## Risks

- Service menus appear in KDE applications, not GTK ones; Open With and the DMS
  gestures remain available there.
- `X-KDE-Submenu` is verified present in the installed KIO binary; if a future
  Dolphin ignores it, the three actions appear as top-level items instead —
  still functional.
- Nautilus 4.x `get_file_items` signature is verified against the installed
  `kdeconnect-share.py` sample; a 3.x host would pass a window first, hence the
  `args[-1]` pattern. The extension must be restarted (`nautilus -q`) after
  installation.

No implementation is approved until this design is accepted.
