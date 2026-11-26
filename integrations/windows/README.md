# Windows legacy context menu — install usage (M3a)

This directory contains the machine-scope registry registration for the
**Built-in Compress** context menu that launches the existing `bic-gui.exe`
through the frozen M1 argv contract. It is a static shell verb: no COM DLL, no
package identity, no code that links `bic-core`, and no copying or modifying of
the binary. Registration writes registry entries only.

Files:

| File | Purpose |
| --- | --- |
| `assets/bic.ico` | source icon, 16×16 and 32×32 frames |
| `shell.rc` | `101 ICON "assets/bic.ico"` (resource ID 101) |
| `register.ps1` | writes the parent verb and four CommandStore children |
| `unregister.ps1` | removes exactly those five keys, nothing else |
| `tests/registration.test.ps1` | offline structural assertions (`-RegFile` only) |
| `tests/icon.test.ps1` | verifies resource 101 resolves from the built exe |

The committed `assets/bic.ico` must keep the 32×32 image as directory entry 0:
`[System.Drawing.Icon]::new()` selects the first entry and `icon.test.ps1`
asserts width 32, so any regeneration must preserve that order.

Both scripts target **Windows PowerShell 5.1** (`powershell.exe`). They use no
modules and no external dependencies.

## Build the binary first

The icon is compiled into `bic-gui.exe` at build time by `crates/bic-gui/build.rs`,
which needs `windres.exe` on Windows. It looks in this order: `BIC_WINDRES`,
`WINDRES`, `windres` on `PATH`, then common MinGW / Git-for-Windows locations.
If none is found, override it explicitly (every cargo command carries the
pinned toolchain prefix):

```powershell
$env:BIC_WINDRES = 'C:\Strawberry\c\bin\windres.exe'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo build --release -p bic-gui
```

The release exe must be at `<InstallDir>\bic-gui.exe` before registration:
`register.ps1` validates that path even in offline `-RegFile` mode.

## Register (requires an administrator token)

The scripts write machine-scope keys under `HKLM` (surfaced through `HKCR`), so
**run the live registration from an elevated PowerShell 5.1 prompt** (Run as
administrator). Without an administrator token the writes fail; the scripts do
not elevate themselves.

From the repository root:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\register.ps1 -InstallDir 'C:\Program Files\Built-in Compress'
```

`-InstallDir` is mandatory and must contain `bic-gui.exe`. No other argument is
needed. The command exits 0 on success.

After registration (and after unregistration), **restart Explorer** so it
re-reads the shell verb registry entries:

```powershell
Stop-Process -Name explorer -Force
```

Explorer restarts automatically. Alternatively `taskkill /f /im explorer.exe`
followed by `start explorer.exe`. Restarting is not performed by the scripts.

## Unregister (requires an administrator token)

`unregister.ps1` removes only the five keys created by `register.ps1` — the
parent `HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress` and the four children
under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell`.
It does not require `bic-gui.exe` to still exist, so cleanup works after an
uninstall. Restart Explorer afterwards as above.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\unregister.ps1 -InstallDir 'C:\Program Files\Built-in Compress'
```

## Offline mode (`-RegFile`): no registry writes

Adding `-RegFile` makes either script emit a Windows Registry Editor 5.00 file
in UTF-16LE and **touch no registry at all**. Use this to inspect or review the
exact payload on a non-elevated host:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\register.ps1 -InstallDir 'C:\Program Files\Built-in Compress' -RegFile .\built-in-compress.reg
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\unregister.ps1 -InstallDir 'C:\Program Files\Built-in Compress' -RegFile .\built-in-compress-remove.reg
```

`register.ps1` writes `[HKEY_...]` additions; `unregister.ps1` writes
`[-HKEY_...]` deletion stubs only. Importing the generated file is a separate,
administrator-gated operator action (`regedit /s <file>` or double-click) and
is not done by these scripts. `register.ps1` still requires
`<InstallDir>\bic-gui.exe` to exist in offline mode; `unregister.ps1` does not.

The offline verification tests use this seam exclusively and never write to
live HKCR/HKLM:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\registration.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\icon.test.ps1 -Binary .\target\release\bic-gui.exe
```

## What M3a deliberately does not do

- **No COM** — no `IExplorerCommand`, `CLSID`, `DllGetClassObject`, or shell
  extension DLL; just static registry verbs using `%1` (never `%*`).
- **No package** — no sparse package, `AppxManifest.xml`, `Add-AppxPackage`, or
  GUID stamping.
- **No signing** — no code-signing certificate, catalog, or SmartScreen /
  Defender handling.
- No binary copy, no new crate, and no changes to the frozen `bic-core`,
  `bic-ipc`, `bic-cli`, schemas, exit codes, output naming or `bic-gui` argv
  forms.
- No live registry writes or elevated registration on the development host.

The runtime acceptance steps that can only be executed on a clean Win11 VM are
listed in `docs/superpowers/2026-11-26-m3a-vm-checklist.md`.
