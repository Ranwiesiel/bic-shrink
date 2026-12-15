# Windows integration (v1.0)

This directory contains the Windows shell integration, signing, packaging, and
installer scripts for Built-in Compress. The shipped menu is a signed sparse
MSIX (top-level Windows 11 context menu) with a legacy registry-menu fallback
for machines where sparse-package registration fails.

All scripts target **Windows PowerShell 5.1** (`powershell.exe`). They do not
require PowerShell modules.

## Supported toolchain

The supported build toolchain for 1.0 is the pinned GNU toolchain:

- Rust target/toolchain: `stable-x86_64-pc-windows-gnu` (select it with
  `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` or
  `rustup toolchain install stable-x86_64-pc-windows-gnu`; `rust-toolchain.toml`
  pins `stable`, which is not the Windows GNU build path)
- MinGW `windres.exe` (or set `BIC_WINDRES` / `WINDRES`)
- NASM and CMake (for dependency builds)
- Inno Setup 6 (`iscc.exe`) for the installer
- Windows SDK (`MakeAppx.exe`, `SignTool.exe`) for packing/signing

Every `cargo` command in this README assumes:

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
```

**MSVC is unsupported in 1.0.** `crates/bic-gui/build.rs` emits PE resources for
the GNU toolchain; MSVC/`rc.exe` support is a follow-up item.

## Stamp the GUI identity (before build)

`crates/bic-gui/build.rs` embeds the Win32 side-by-side MSIX identity resource
at **build time** (it panics if `BIC_APP_MANIFEST` points to a missing path).
Stamp the identity first, then build. Use an absolute path for
`BIC_APP_MANIFEST` because `build.rs` resolves a relative path against the
`crates/bic-gui` package directory, not the repo root.

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
New-Item -ItemType Directory -Force .\integrations\windows\identity | Out-Null
cargo xtask stamp-msix-identity --publisher 'CN=Ronggo' --out .\integrations\windows\identity\app.manifest
$env:BIC_APP_MANIFEST = (Join-Path (Get-Location) 'integrations\windows\identity\app.manifest')
```

Keep the generated identity file outside `staging\` so MakeAppx does not pack
it. (The committed `integrations/windows/app.manifest` is the default dev
identity; for a release build use the stamped output above.)

## Build

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
# $env:BIC_APP_MANIFEST must already point at the stamped identity (see above).
cargo build --release -p bic-gui -p bic-cli -p bic-win-shell
```

The icon is compiled into `bic-gui.exe` by `crates/bic-gui/build.rs`. The build
looks for `windres.exe` via `BIC_WINDRES`, `WINDRES`, `PATH`, then common
MinGW/Git-for-Windows locations. Override it explicitly when needed:

```powershell
$env:BIC_WINDRES = 'C:\msys64\mingw64\bin\windres.exe'
```

Cargo emits `bic_win_shell.dll` (underscores). The installer stages copy-renames
for the packaged names (`bic-win-shell.dll` and the dev-named copy) via
`DestName:` and never modifies a source file.

## Release certificate (one-time operator step)

Generate the release certificate **once**, outside the repository:

```powershell
$env:BIC_PFX_PASSWORD = '<strong password; do not print or commit>'
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\new-release-cert.ps1 `
  -PfxPath 'C:\secure\path\outside-repo\bic-release.pfx' `
  -ExpectedSignerOut '.\integrations\windows\expected-signer.txt'
```

The script requires `-PfxPath` (must be outside the repository) and reads the
PFX password from `BIC_PFX_PASSWORD` (it refuses when the variable is empty and
never prints it). It creates an RSA-3072, SHA-256, 10-year, code-signing-only
self-signed certificate for `CN=Ronggo` (`BasicConstraints CA:false`). It
exports the password-protected PFX to `-PfxPath`, prints the subject and SHA-1
thumbprint, and writes `expected-signer.txt` only when `-ExpectedSignerOut` is
passed:

```text
subject=CN=Ronggo
sha1=<40 hex characters>
```

Commit `expected-signer.txt`. Keep the PFX and its password outside the repo
(GitHub Actions secrets `BIC_PFX_BASE64` / `BIC_PFX_PASSWORD` and an offline
backup). See `SECURITY.md` for custody and compromise guidance.

## Stamp the Appx manifest (for packaging)

Stamp the Appx package identity manifest used by `MakeAppx` (this is separate
from the GUI identity resource, which was stamped before the build):

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
cargo xtask stamp-manifest --mode release --out .\integrations\windows\staging\AppxManifest.xml --publisher 'CN=Ronggo'
```

These are **different manifests** and must not be confused:

- `stamp-manifest` emits the `<Package>` Appx identity used by `MakeAppx`. It is
  **not** a valid GUI identity resource.
- `stamp-msix-identity` (already run before build) emits the `<assembly><msix>`
  Win32 side-by-side resource consumed by `crates/bic-gui/build.rs` via
  `BIC_APP_MANIFEST`.

Keep the GUI identity resource outside `staging\` so MakeAppx does not pack it.
The `msix` attributes must match `Identity/@Publisher`, `Identity/@Name`, and
`Application/@Id`; a mismatch produces registration error `0x80073D54`.

## Stage, pack, and sign

Prepare a staging directory containing the built binaries, the stamped
`AppxManifest.xml`, `Assets\` (exact casing), the registration/install scripts,
`expected-signer.txt`, `THIRD-PARTY-NOTICES.txt`, and `LICENSE`. Do not place the signed
`.msix` inside the staging directory (MakeAppx packs every file under staging).

Sign the binaries and package with the release certificate:

```powershell
$env:BIC_PFX_PASSWORD = '<secret supplied by the operator, never printed>'

powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\sign.ps1 `
  -Mode release `
  -PfxPath '<release pfx outside the repo>' `
  -Manifest .\integrations\windows\staging\AppxManifest.xml `
  -SourceDir .\integrations\windows\staging `
  -Output .\integrations\windows\output\BuiltInCompress.msix `
  -MakeAppxPath 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\MakeAppx.exe' `
  -SignToolPath 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\SignTool.exe'
```

`sign.ps1` verifies the certificate subject matches the stamped
`Identity/@Publisher` and refuses to sign otherwise. It rejects an output path
inside `-SourceDir`. Use `-Preview` to print the resolved commands without
invoking SDK tools.

The release flow signs `bic-gui.exe`, `bic.exe`, `bic-win-shell.dll`, the
`.msix`, and the installer with the same identity.

## Build the installer

```powershell
iscc.exe .\integrations\windows\installer\setup.iss
```

The script reads `integrations/windows/installer/version.iss` (generated from
`Cargo.toml` by `cargo xtask release-version`; do not hand-edit it). It consumes
the prebuilt `staging\` and the signed `.msix` from `output\`. The installer
never copies from or modifies a source file.

## Installer / uninstall flow (what ships)

`BuiltInCompress-setup-<version>.exe` (`ArchitecturesInstallIn64BitMode=x64compatible`,
`PrivilegesRequired=admin`, installs to `{autopf}\Built-in Compress`, i.e.
`C:\Program Files\Built-in Compress` on x64 Windows) does:

1. Stops `bic-gui.exe` if running.
2. Trusts the pinned publisher certificate automatically; there is no consent
   prompt. The pinned SHA-1 thumbprint is documented in the root README.
3. Runs `trust-package-signer.ps1 -Package ... -ExpectedSignerFile ...`. The
   script validates the signer subject/thumbprint, self-
   signed chain, code-signing-only EKU, and `CA:false`, then adds the cert to
   `LocalMachine\TrustedPeople` only. It never touches `Root`, `AuthRoot`, or
   `CA`.
4. Runs `uninstall-menu.ps1` with `-NoExplorerRestart -KeepCertificate` to
   clean the previous registration without dropping trust the user already
   granted (only a real uninstall removes the pinned certificate), then
   `install-menu.ps1 -InstallDir ... -Package ... -ExpectedSignerFile ...`.
   The same cleanup also removes files that 0.x left in `{app}`
   (`bic-win-shell-0.1.0-dev1.dll`, `trust-dev-cert.ps1`) once the old package
   is unregistered.
5. `install-menu.ps1` registers the sparse package for the installing account.
   In the installer flow this is a reinstall (step 4 removes the previous
   registration first). When run standalone, `install-menu.ps1` upgrades in place
   or handles downgrade by deregistering then registering. If registration fails
   (or is simulated), it falls back to the legacy `register.ps1` menu, writes
   `MenuMode=legacy`, and keeps the product usable.
6. Restarts Explorer once (from `install-menu.ps1`) so the menu is visible (open
   Explorer windows close).

Uninstall runs `uninstall-menu.ps1`, which:

- removes the sparse package if present;
- removes the five legacy registry keys if present;
- removes the pinned certificate thumbprint from `LocalMachine\TrustedPeople`
  and `CurrentUser\TrustedPeople`;
- deletes `HKLM\SOFTWARE\BuiltInCompress`;
- leaves `%APPDATA%\BuiltInCompress\config.toml` in place.

## Manual install / uninstall (support / development)

Register or remove the menu without running the installer (elevated
PowerShell 5.1). `-Preview` prints the exact plan without making live changes:

```powershell
# Install / upgrade (sparse package first, legacy fallback on failure)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\install-menu.ps1 `
  -InstallDir 'C:\Program Files\Built-in Compress' `
  -Package 'C:\Program Files\Built-in Compress\BuiltInCompress.msix' `
  -ExpectedSignerFile 'C:\Program Files\Built-in Compress\expected-signer.txt'

# Uninstall
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\uninstall-menu.ps1 `
  -InstallDir 'C:\Program Files\Built-in Compress' `
  -PackageName BuiltInCompress `
  -ExpectedSignerFile 'C:\Program Files\Built-in Compress\expected-signer.txt'
```

After registration or unregistration, restart Explorer to reload shell state:

```powershell
Stop-Process -Name explorer -Force
```

Legacy registry scripts remain available as the fallback/debug path:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\register.ps1 -InstallDir 'C:\Program Files\Built-in Compress'
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\unregister.ps1 -InstallDir 'C:\Program Files\Built-in Compress'
```

`register.ps1` / `unregister.ps1` support `-RegFile <path>` to emit a `.reg`
payload without writing HKLM/HKCR.

## Dev mode

For local development, build and stamp with dev mode and use a dev-signed
package/certificate as appropriate for your machine. Do not use the release PFX.
`sign.ps1 -Mode dev` is the dev signing path; release signing uses
`-Mode release` with the operator-supplied PFX.

`register-sparse.ps1` / `unregister-sparse.ps1` are lower-level package
registration helpers (also support `-Preview`). `unregister-sparse.ps1` accepts
only `BuiltInCompress` as the package name.

SmartScreen reputation is not provided by the self-signed certificate; a public
CA/EV certificate is required for reputation (out of scope for 1.0).

If `dllhost.exe` holds a lock on the shell DLL during a dev rebuild, release it
with `taskkill /f /im dllhost.exe` and then restart Explorer.

## Certificate removal

The uninstaller removes the pinned thumbprint from `LocalMachine\TrustedPeople`
and `CurrentUser\TrustedPeople`. It does not remove certificates trusted by
older development builds: 0.x shipped `trust-dev-cert.ps1`, which trusted the
dev-signed package's certificate (also subject `CN=Ronggo`, but a different
thumbprint). After upgrading from 0.x, remove leftover `CN=Ronggo`
certificates whose thumbprint is not the pinned one with `certmgr.msc` (or the
equivalent PowerShell store API). Manual removal of the pinned certificate
(PowerShell, elevated):

```powershell
$thumb = '834A05506F3367EBA20B3096AD9DA5DB6374CA58'
foreach ($scope in 'LocalMachine','CurrentUser') {
  $store = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPeople', $scope)
  $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
  try {
    @($store.Certificates | Where-Object { $_.Thumbprint -eq $thumb }) | ForEach-Object { $store.Remove($_) }
  } finally { $store.Close() }
}
```

## Offline tests

These tests do not register packages or write HKCR/HKLM:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\registration.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\icon.test.ps1 -Binary .\target\release\bic-gui.exe
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\manifest.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\package.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\exports.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\trust-signer.test.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\tests\install-menu.test.ps1
```
