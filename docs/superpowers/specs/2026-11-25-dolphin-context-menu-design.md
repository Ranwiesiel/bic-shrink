# Dolphin context menu — short design

**Status:** Draft for review
**Date:** 2026-11-28
**Scope:** Small change; design only until approved.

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
2. **Nautilus extension** — `nautilus-python` would give a real submenu in
   Nautilus, exactly as the original spec §9.4 planned, but the package is not
   installed; it would add a Python extension dependency. Deferred.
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
- No Rust, QML, or plugin-manifest changes. The three target byte values stay
  **512000 / 1048576 / 2097152**. All commands remain local argv arrays; no
  network permission is added.
- Non-goals: Custom target in the context menu (still launcher-only), Nautilus
  extension, DMS File Manager (its context menu is hard-coded).

## Risks

- Service menus appear in KDE applications, not GTK ones; Open With and the DMS
  gestures remain available there.
- `X-KDE-Submenu` is verified present in the installed KIO binary; if a future
  Dolphin ignores it, the three actions appear as top-level items instead —
  still functional.

No implementation is approved until this design is accepted.
