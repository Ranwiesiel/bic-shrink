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

---

## M3b — signed sparse package and Inno Setup installer

M3a above stays unchanged as the rollback path. M3b adds a signed sparse
package, a thin COM surrogate DLL, and an Inno Setup installer (R1). All scripts
are **Windows PowerShell 5.1 only** (`powershell.exe`, never `pwsh`).

### Prerequisites (R13)

`MakeAppx.exe` and `SignTool.exe` come from the Windows SDK; `iscc.exe` is the
Inno Setup 6 compiler. **None of these are on this development host**, so
packing, signing and installer compilation are build-host/VM gates, not steps
that can be completed here. The GUI build still needs `windres.exe` (see
above). Offline substitutes are `tests/manifest.test.ps1`,
`tests/exports.test.ps1`, `tests/registration.test.ps1` and
`tests/package.test.ps1`; they never register a package or write HKCR/HKLM.

### Dev loop

Every cargo command carries the pinned prefix:

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo build --release -p bic-win-shell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask stamp-manifest --mode dev --out .\staging\AppxManifest.xml
```

Cargo emits `bic_win_shell.dll` (underscores); the manifest pins
`bic-win-shell-0.1.0-dev1.dll` (or `bic-win-shell.dll` for release). The
installer stages that copy-rename with `DestName:` and keeps the manifest's
`Assets\` directory casing verbatim. Stage the stamped manifest, the three
PNGs under `Assets\`, the binaries and the four registration scripts into
`integrations\windows\staging\` before running `iscc.exe`; `setup.iss` reads the
signed `.msix` from the sibling `integrations\windows\output\` directory. The
installer never copies from or modifies a source file.

`sign.ps1 -Mode dev` generates a self-signed certificate with Subject exactly
`CN=Ronggo` when absent, packs with `MakeAppx pack /o /nv`, signs with
`SignTool sign /fd SHA256 /a`, and imports the public `.cer` into
`Cert:\CurrentUser\TrustedPeople`. The dev signing secret is generated in the
process and is never printed. Only per-user trust is touched here; per-machine
provisioning is a release follow-up.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\sign.ps1 -Mode dev -Manifest .\integrations\windows\staging\AppxManifest.xml -SourceDir .\integrations\windows\staging -Output .\integrations\windows\output\BuiltInCompress.msix -MakeAppxPath 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\MakeAppx.exe' -SignToolPath 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\SignTool.exe'
```

`-MakeAppxPath` and `-SignToolPath` override PATH discovery for the two SDK
tools; omit them to let `sign.ps1` resolve `MakeAppx.exe`/`SignTool.exe` from
`PATH` (it fails with a clear error when absent). `-Output` defaults to the
sibling `.\integrations\windows\output\BuiltInCompress.msix` and is created if
missing. `sign.ps1` **rejects an output path inside `-SourceDir`**: MakeAppx
packs every file under the staged directory, so writing the package there would
fold the previous run's signed `.msix` into the next one (`/nv` disables
validation). `-Preview` resolves the defaults and prints the exact tool commands
without creating a certificate, importing trust, or invoking an SDK tool.

Registration is per-user and can be inspected offline with `-Preview`, which
prints the exact cmdlet command and makes **no** live call:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\register-sparse.ps1 -Manifest .\integrations\windows\output\BuiltInCompress.msix -ExternalLocation .\integrations\windows\staging -Preview
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\unregister-sparse.ps1 -Preview
```

`unregister-sparse.ps1` accepts only `BuiltInCompress` (`-PackageName` defaults
to it and is constrained by `ValidateSet` plus a hard guard), so a typo cannot
remove an unrelated user package.

After changing the manifest or CLSID, re-register the sparse package and
restart Explorer so the shell re-reads the extension:

```powershell
Stop-Process -Name explorer -Force
```

Explorer restarts automatically. If `dllhost.exe` holds a lock on a surrogate
DLL during a rebuild, release it with `taskkill /f /im dllhost.exe` and restart
Explorer again. Both steps are operator actions, not script side effects.

Installer build and the ruled M3a transition (run elevated on the VM only):

```powershell
iscc.exe .\integrations\windows\installer\setup.iss
```

Install runs M3a `unregister.ps1` and then sparse registration; uninstall runs
`unregister-sparse.ps1` and then M3a `unregister.ps1`, in that order.

### Release gate (R2)

The release certificate is **deferred**: do not invent one here. When the real
certificate arrives, pass its exact Subject through stamping and make the GUI
identity resource match it:

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask stamp-manifest --mode release --out .\integrations\windows\staging\AppxManifest.xml --publisher '<release certificate Subject>'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask stamp-msix-identity --publisher '<release certificate Subject>' --out .\integrations\windows\identity\app.manifest
$env:BIC_APP_MANIFEST = '.\integrations\windows\identity\app.manifest'
$env:BIC_PFX_PASSWORD = '<secret supplied by the operator, never printed>'
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\sign.ps1 -Mode release -PfxPath '<release pfx>' -Manifest .\integrations\windows\staging\AppxManifest.xml -SourceDir .\integrations\windows\staging -Output .\integrations\windows\output\BuiltInCompress.msix
```

These are **two different manifests** and must not be confused:
`stamp-manifest` emits the `<Package>` Appx identity used by `MakeAppx`; it is
*not* a valid GUI identity resource. `stamp-msix-identity` emits the
`<assembly><msix>` Win32 side-by-side resource that `BIC_APP_MANIFEST` feeds to
`crates/bic-gui/build.rs`, with `publisher`/`packageName`/`applicationId` taken
from the same release values. Keep that file **outside** `staging\` so MakeAppx
does not pack it. `build.rs` rejects a `<Package>` override outright. The `msix`
attributes must match `Identity/@Publisher`, `Identity/@Name` and
`Application/@Id`; `tests/manifest.test.ps1` asserts this for both the committed
dev `app.manifest` and a release stamp. A mismatch produces registration error
0x80073D54. `sign.ps1` asserts the certificate Subject equals the stamped
`Identity/@Publisher` and refuses to sign otherwise. SmartScreen reputation
requires a public CA/EV certificate from the release process; it is a
documented limitation and is **never bypassed** on this host or the VM.

Clean-VM runtime checks are listed in
`docs/superpowers/2026-11-26-m3b-vm-checklist.md` and remain unexecuted here.
