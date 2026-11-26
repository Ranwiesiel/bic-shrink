# M3b — Windows Modern Context Menu (Sparse Package + COM + Signing) — Design Specification

**Status:** Draft for review
**Date:** 2026-11-26
**Owners:** Windows track + core (Ronggo)
**Branch:** `feat/m3b-modern-menu` (off `main` at `78d7ccd`)
**Base:** `78d7ccd` (clean; M3a merged via PR #4; 149 workspace tests green)

**Authority.** This document is subordinate to
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (the binding
spec), especially §3.1, §3.2, §5 (Rule 2), §8.1, §9.3, §12 and §13. M3a
authority is `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md`;
its conventions and ledger discipline carry forward. M2 (Nautilus/Arch) and the
collaborator's DMS plugin are the Linux track and out of scope. No contract is
changed except the single additive request field ruled in R5 below.

---

## 1. What M3b is

A packaged, signed Windows Shell extension that puts the four compressed-file
verbs in the **top-level** Windows 11 context menu. The shell loads a thin
surrogate COM DLL in `dllhost.exe`; the DLL never links the engine and only
launches the existing `bic-gui` through the frozen `--request` form.

**In scope:** `crates/bic-win-shell/` cdylib; sparse-package manifest template
and stamping; identity wiring for `bic-gui.exe`; dev signing and registration,
Inno Setup packaging with the ruled M3a transition; offline structural tests;
`Invoke` timing harness; same-session cold-start A/B; VM checklist; SDD ledger.

**Not in M3b:** any change to `bic-core`, the CLI, `SCHEMA`, exit codes 0/1/2/3/4,
output naming, or the `bic_ipc` wire contract beyond R5; M3a redesign; Linux;
macOS; cloud/network code; format conversion; M4. ARM64 is explicitly deferred
(R4). Custom paths stay offline and local.

---

## 2. Recorded rulings and verified findings

These are inputs to the plan, not decisions to re-make during implementation.
Every ruling carries what it costs if wrong.

| # | Ruling / finding | Cost if wrong |
|---|---|---|
| R1 | **O3 resolved: Inno Setup** is the installer that lays down files and registers the signed sparse package. | Rewriting `setup.iss` in WiX/MSIX-only later; packaging delay. |
| R2 | **Dev signing:** locally generated self-signed certificate, Subject exactly `CN=Ronggo`, imported into `TrustedPeople`. Release certificate deferred and parameterized; `sign.ps1` asserts cert Subject == `Identity/@Publisher`. SmartScreen reputation is a documented release limitation, never bypassed. | Unsigned or mis-signed package fails `Add-AppxPackage` (0x800B0109) or is blocked on the VM; re-stamp two manifests and re-sign when a real cert arrives. |
| R3 | **M3a transition:** M3b install runs M3a `unregister.ps1`; uninstall reverses both. Legacy verbs are not kept. | No fallback if sparse registration fails on the VM; rollback is the documented legacy `register.ps1`. |
| R4 | **Target matrix: x64 only.** DLL architecture matches Explorer's for this matrix. ARM64 is a follow-up with its own package and VM checks. | ARM64 machines see no menu. |
| R5 | **One additive, optional field** `show_custom_ui: bool` (serde `default = false`) on `bic_ipc::Request`, honored by `bic-gui` as `ViewState.custom_visible = true`. `SCHEMA` stays 1; all existing callers unchanged. Needed because `state::initial_view` currently treats every `--request` launch as unattended, so `action:"custom"` alone cannot open the full GUI. | Touches the jointly-owned `bic-ipc` crate; the Linux collaborator must see the additive field. Without it the Custom verb opens the compact progress window with no target picker. |
| R6 | Design sections 1 and 2 approved by the operator before writing this spec. | — |
| R7 | **Thin shim approach:** Rust `windows-rs` `#[implement(IExplorerCommand)]`, one parameterized command class, children from `EnumSubCommands`. Rejected: C++/WinRT (new toolchain, breaks Rust-only seam) and full MSIX-only (contradicts binding §9.3). | A C++ toolchain or a spec deviation would be introduced. |
| R8 | **Verified manifest shape** (MS Learn, current pages; real-world VS Code / PowerToys / Zed / WinMerge / Sandboxie manifests): `desktop4:Extension Category="windows.fileExplorerContextMenus"` → `desktop4:FileExplorerContextMenus` → `desktop5:ItemType Type="*"` → `desktop5:Verb Id Clsid`. `desktop5:Extension` does not exist in the current schema; the brief's wording is interpreted as the `desktop4` extension with `desktop5` item/verb elements. | An invalid namespace breaks package registration; recorded here rather than silently guessed. |
| R9 | **`IExplorerCommand::GetCanonicalName` returns a GUID**, not a string (MS Learn API reference; windows-rs `Result<GUID>`). Therefore `bic.root`, `bic.to500kb`, `bic.to1mb`, `bic.to2mb`, `bic.custom` are the manifest `Verb Id` and internal verb keys; the COM method returns a stable GUID and is not the carrier of those strings. | Confusing the two makes `EnumSubCommands` children unreachable or unverifiable. |
| R10 | Verification split: offline structural/export/JSON/timing/A/B here; runtime registration and menu checks only on a clean Win11 VM. No live HKCR/HKLM or elevated registration on the operator's host. | Claiming unverified runtime success, or mutating the operator's machine. |
| R11 | Work happens on `feat/m3b-modern-menu` in an isolated worktree; SDD ledger preserved under `docs/superpowers/`. Branch is never pushed, PR'd or merged without the operator's instruction. | Integration without operator consent. |
| R12 | PowerShell 5.1 only (`powershell.exe`; no `pwsh`); generated `.reg` files stay UTF-16LE from M3a. Every cargo command carries `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`. | Script or toolchain incompatibility on this host. |
| R13 | **SDK/Inno tools are absent on this development host** (`MakeAppx.exe`, `SignTool.exe`, `dumpbin.exe`, `iscc.exe` all NOT FOUND; `windres.exe` is at `C:\Strawberry\c\bin\windres.exe`). Manifest packing, signing, and Inno compilation are build-host/VM gates; offline substitutes are XML structural tests and a PE export-table parser. | Claiming a signed package was produced here, or leaving exports unverified. |

Verified MS Learn sources (current pages): *Grant package identity by packaging
with external location manually* (sparse template, cert trust, per-user/per-machine
registration, troubleshooting codes); `uap10:AllowExternalContent`;
`desktop4:FileExplorerContextMenus`; `desktop4:ItemType`; `desktop5:ItemType`;
`desktop5:Verb`; `com:SurrogateServer` and `com:Class (in SurrogateServer)`;
`IExplorerCommand::GetCanonicalName`.

---

## 3. Architecture and file layout

```
crates/bic-win-shell/                 NEW, cfg(windows), cdylib
  Cargo.toml                          windows dependency only; no bic-* deps
  src/lib.rs                          exports, factory, command, enum, JSON, spawn
  src/verb.rs                         verb keys, titles, targets, action mapping
  src/request.rs                      minimal UTF-8 JSON writer (no serde)
  src/spawn.rs                        CreateProcessW + breakaway fallback
  tests/                              #[cfg(windows)] unit/integration tests
integrations/windows/
  AppxManifest.xml.template           NEW: sparse identity + COM + context menu
  register-sparse.ps1                 NEW: Add-AppxPackage -ExternalLocation
  unregister-sparse.ps1               NEW: Remove-AppxPackage, no residue
  sign.ps1                            NEW: dev/release pack + sign + trust
  installer/setup.iss                 NEW: Inno Setup script (M3a transition)
  assets/                             existing bic.ico + sparse package PNGs
  tests/manifest.test.ps1             NEW: structural manifest assertions
  tests/exports.test.ps1              NEW: PE export table check
  register.ps1 / unregister.ps1       existing, unchanged (M3a rollback path)
  README.md                           updated: M3b dev loop + VM pointer
crates/bic-gui/build.rs               + side-by-side msix manifest resource
crates/bic-ipc/src/lib.rs             + R5 additive field
crates/bic-gui/src/state.rs           + R5 consumption
xtask/src/...                         + stamp-manifest, dev CLSID/DLL naming
docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md       this spec
docs/superpowers/plans/2026-11-26-m3b-modern-menu.md              plan
docs/superpowers/2026-11-26-m3b-sdd-ledger.md                     preserved ledger
docs/superpowers/2026-11-26-m3b-vm-checklist.md                   VM checklist
docs/superpowers/2026-11-26-m3b-invoke-bench.md                   Invoke timing
docs/superpowers/2026-11-26-m3b-cold-start-check.md               same-session A/B
```

**Rule 2 holds:** the DLL must not link `bic-core`, parse a PDF, compress a byte,
or read config. The only Rust change outside the new crate and xtask is R5, which
is platform-neutral. Icon resource 101 stays embedded in `bic-gui.exe`; do not
duplicate or renumber it.

---

## 4. COM contract

### 4.1 Exports and factory

- `DllGetClassObject(rclsid, riid, ppv)` handles only the stamped CLSID and
  `IID_IClassFactory`; anything else returns `CLASS_E_CLASSNOTAVAILABLE`.
- `DllCanUnloadNow()` returns `S_OK` only when the live-object and server-lock
  counts are both zero, otherwise `S_FALSE`.
- `IClassFactory::CreateInstance` produces a root `ExplorerCommand`; aggregated
  creation is refused (`CLASS_E_NOAGGREGATION`). `LockServer` adjusts the lock count.

### 4.2 Command tree

| Key | Title | Target | Request action | `show_custom_ui` |
|---|---|---:|---|---|
| `bic.root` | `Built-in Compress` | — | — | — |
| `bic.to500kb` | `To 500 KB` | 512000 | `preset` | false |
| `bic.to1mb` | `To 1 MB` | 1048576 | `preset` | false |
| `bic.to2mb` | `To 2 MB` | 2097152 | `preset` | false |
| `bic.custom` | `Custom…` | 1048576 | `custom` | true |

The same Rust class is instantiated with a verb key; the root returns
`ECF_HASSUBCOMMANDS` and `EnumSubCommands` yields the four children in the table
order. `GetCanonicalName` returns the class's stable GUID (R9). `GetIcon` returns
`<install>\bic-gui.exe,-101` for root and children; the VM checks that Explorer
renders it rather than a fallback. `GetToolTip` returns `E_NOTIMPL`.

`GetState` is hot: it returns `ECS_ENABLED` from a cache keyed on the
`IShellItemArray` pointer stored on the instance. No file I/O, no config read,
no path enumeration on that path.

### 4.3 `Invoke` (target: return in < 5 ms)

1. `IShellItemArray::GetCount` / `GetItemAt` / `GetDisplayName(SIGDN_FILESYSPATH)`;
   on failure for an item, retry with `SIGDN_DESKTOPABSOLUTEPARSING`. Skip items
   that yield no path; never fail the whole batch for one bad item.
2. Build a schema-1 request JSON with the verb's action/target/policy `auto`,
   `origin: "win-shell"`, and `show_custom_ui` per the table. Write it to a unique
   file under `GetTempPathW`. The JSON writer is hand-rolled, UTF-8, and escapes
   paths correctly; no `serde` dependency in the DLL. Locate `bic-gui.exe` in the
   DLL's own module directory, independently of the request-file location.
3. `CreateProcessW` on `<module-dir>\bic-gui.exe --request <request-file>` with
   `CREATE_BREAKAWAY_FROM_JOB`. On `ERROR_ACCESS_DENIED` (error 5), retry without
   that flag. Do not wait for the child. No `CREATE_NO_WINDOW`: the progress
   skeleton must be visible.
4. Return `S_OK`. Request files are small and left in `%TEMP%` for OS cleanup;
   no cleanup thread in the hot path.

The frozen GUI side already accepts this form (`argv::parse("--request …")`),
checks `SCHEMA`, and maps `action` through `job::job_options`; R5 makes the Custom
verb open the full GUI with the request target prefilled.

---

## 5. Sparse manifest and identity

One template, stamped by `xtask stamp-manifest` into dev and release variants.
Dev uses a distinct CLSID and `bic-win-shell-<version>-devN.dll`; release pins a
stable CLSID and `bic-win-shell.dll`. Changing either requires re-registration
and an Explorer restart (§7).

| Token | Dev value | Release value |
|---|---|---|
| `@PUBLISHER@` | `CN=Ronggo` | release certificate Subject (R2) |
| `@VERSION@` | `0.1.0.0` | product version, four-part |
| `@APP_ID@` | `BuiltInCompress` | `BuiltInCompress` |
| `@CLSID@` | generated dev GUID, committed once | generated release GUID, committed once and stable |
| `@DLL@` | `bic-win-shell-0.1.0-dev1.dll` | `bic-win-shell.dll` |
| `@EXE@` | `bic-gui.exe` | `bic-gui.exe` |

Both CLSIDs are committed constants (not regenerated per build) so repeat
registrations are reproducible; `xtask` only selects between them.

```xml
<Package IgnorableNamespaces="uap uap10 rescap com desktop4 desktop5"
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4"
  xmlns:desktop5="http://schemas.microsoft.com/appx/manifest/desktop/windows10/5">
  <Identity Name="BuiltInCompress" Publisher="@PUBLISHER@" Version="@VERSION@"
            ProcessorArchitecture="neutral" />
  <Properties>
    <DisplayName>Built-in Compress</DisplayName>
    <PublisherDisplayName>Ronggo</PublisherDisplayName>
    <Logo>Assets\storelogo.png</Logo>
    <uap10:AllowExternalContent>true</uap10:AllowExternalContent>
  </Properties>
  <Resources><Resource Language="en-us" /></Resources>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0"
                        MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
  </Capabilities>
  <Applications>
    <Application Id="@APP_ID@" Executable="@EXE@"
                 uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
      <uap:VisualElements AppListEntry="none" DisplayName="Built-in Compress"
        Description="Offline file compression" BackgroundColor="transparent"
        Square150x150Logo="Assets\Square150x150Logo.png"
        Square44x44Logo="Assets\Square44x44Logo.png" />
      <Extensions>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="*">
              <desktop5:Verb Id="bic.root" Clsid="@CLSID@" />
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer>
              <com:Class Id="@CLSID@" Path="@DLL@" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
```

`unvirtualizedResources` is mandatory: without it, writes beside the source are
silently virtualized into `LocalState`. `AppListEntry="none"` keeps the identity
package out of the installed-apps list. `ProcessorArchitecture="neutral"` lets
one identity package serve the x64 files (R4).

`bic-gui.exe` gains a Win32 side-by-side manifest resource with
`<msix xmlns="urn:schemas-microsoft-com:msix.v1" publisher="@PUBLISHER@"
packageName="BuiltInCompress" applicationId="@APP_ID@" />` so the GUI process
carries the package identity; its values must match the identity manifest exactly
(MS Learn error 0x80073D54). M3a's resource 101 and build branch are preserved.

---

## 6. Signing, registration, and installer

`sign.ps1 -Mode dev|release`:
- **dev:** generate a self-signed cert with Subject `CN=Ronggo` if absent; pack
  the stamped manifest with `MakeAppx pack /o /nv /d <dir> /p <out>.msix`; sign
  with `SignTool sign /fd SHA256 /a /f <pfx> /p <password>`; export the public
  `.cer` and import it into `Cert:\CurrentUser\TrustedPeople`.
- **release:** accept a PFX path and password via environment variable (never
  printed or logged); assert cert Subject == `@PUBLISHER@`; document that a
  public CA/EV cert is required for SmartScreen reputation — never bypass it.

`register-sparse.ps1 -Manifest <file> -ExternalLocation <dir>` calls
`Add-AppxPackage -Path <file> -ExternalLocation <dir>`; `unregister-sparse.ps1
-PackageName BuiltInCompress` removes exactly that package. Both accept a
preview mode for offline tests. VM-only per-machine provisioning is documented
as a release follow-up; M3b verifies the per-user path.

`installer/setup.iss` (Inno Setup, R1): installs `bic-gui.exe`, the stamped
DLL, the signed `.msix` and both script pairs to one directory; elevated install
runs M3a `unregister.ps1` (R3) and sparse registration; uninstall reverses both
and leaves no residue. It never copies or modifies a source file.

Dev loop: changing the manifest or CLSID needs `Add-AppxPackage` re-registration
and `Stop-Process -Name explorer -Force`; a locked DLL needs
`taskkill /f /im dllhost.exe`. Both are documented in `README.md` and the VM
checklist.

---

## 7. Testing and verification

**Offline on this host (R10/R13):**
- `tests/manifest.test.ps1` (PS 5.1): parse stamped XML and assert every element,
  namespace, token substitution, exact CLSID/DLL/publisher, four verb keys in the
  DLL tests, and absence of legacy registry keys or file-copy commands.
- `tests/exports.test.ps1`: parse the PE export table of the built DLL and require
  `DllGetClassObject` and `DllCanUnloadNow`; no `dumpbin` needed.
- Rust tests: verb table → JSON round-trip through `bic_ipc::Request` (schema 1,
  origin `win-shell`, `show_custom_ui`), factory/CLSID refusal paths, `GetState`
  constant/cache, path fallback ordering, and breakaway-failure fallback.
- `cargo test --workspace`, `cargo fmt --all -- --check`, and
  `cargo check -p bic-core --target wasm32-unknown-unknown` must pass.
- `Invoke` timing harness: build a real `IShellItemArray` with 500 paths, call
  `Invoke` 100 times, report p50/p95 against the 5 ms target in
  `docs/superpowers/2026-11-26-m3b-invoke-bench.md`.
- Same-session A/B cold-start: build control `main` binary and M3b binary on this
  host back-to-back, 50 launches each, record p50/p95 and deltas in
  `docs/superpowers/2026-11-26-m3b-cold-start-check.md`. Restore
  `docs/superpowers/2026-11-25-m1-cold-start-bench.md` after every run; never
  compare a 2026-11-26 binary against the stale 29.534 ms M1 baseline.
- Existing M3a icon test must still resolve resource 101 from `bic-gui.exe`.

**Clean Win11 VM only (new checklist, operator-run):** elevated registration;
top-level menu (not "Show more options"); four verbs with icon; a 500-file
multi-select producing ONE invocation with a request JSON; spaces/Unicode paths;
output beside the source (not LocalState); signed install recognized by
Defender/SmartScreen; residue-free unregistration; Inno install/uninstall with
the M3a transition. ARM64 checks are out of scope (R4).

### Supersession of M3a VM checks

The new M3b checklist **supersedes** M3a items 4–8 (legacy menu presence,
icons, verb list — now top-level and package-registered), 9–13 (argv invocation,
multi-select, spaces/Unicode, large-selection cap — now one request-JSON
invocation), and 14–16 (legacy unregistration residue — now sparse-package
residue plus the ruled transition). M3a items 1–3 (clean VM provisioning and
Explorer cache reset) are reused, not superseded. All M3a items remain
**unexecuted** here; the M3b checklist records which have become obsolete.

---

## 8. Risks and deferred items

| Risk / deferral | Handling |
|---|---|
| `dllhost.exe` locks the DLL | versioned dev DLL names + documented `taskkill /f /im dllhost.exe` |
| Registration does not refresh | re-register + Explorer restart after manifest/CLSID changes |
| Self-signed cert fails registration | import `.cer` into TrustedPeople; error codes documented |
| SmartScreen reputation absent with dev cert | documented release gate; no bypass |
| Package identity missing at runtime | side-by-side `msix` metadata asserted equal to identity manifest |
| Request files accumulate in `%TEMP%` | small, unique, OS cleanup; no hot-path work |
| ARM64 unsupported | R4; follow-up with second DLL/manifest and VM checks |
| SDK/Inno tools absent here | R13; build-host/VM gates with offline substitutes |

---

## 9. Files and ownership

| Area | Files | Owner |
|---|---|---|
| Shell shim | `crates/bic-win-shell/**` | Ronggo |
| Additive field | `crates/bic-ipc/src/lib.rs`, `crates/bic-gui/src/state.rs` | Ronggo; collaborator to be notified |
| Identity resource | `crates/bic-gui/build.rs` | Ronggo (preserve resource 101) |
| Windows integration | `integrations/windows/**` | Ronggo |
| Stamping | `xtask/src/**` | Ronggo |
| Docs | this spec, plan, VM checklist, invoke bench, A/B check, ledger | Ronggo |

The branch is not pushed, no PR is opened, and nothing is merged without the
operator's instruction.

---

## 10. Acceptance criteria

1. Release build exposes both COM exports; stamped manifest passes structural
   validation; icon 101 still resolves from `bic-gui.exe`.
2. Request JSON round-trips with `schema: 1`, `origin: "win-shell"`, and the
   Custom verb opens the full GUI via R5.
3. All offline gates pass; `Invoke` p50 under 5 ms; same-session cold-start A/B
   reports deltas with M1 evidence restored.
4. Spec, plan, invoke bench, A/B check, VM checklist and preserved SDD ledger are
   committed; every ruling is in the ledger with cost-if-wrong.
5. Clean-VM items are listed as unexecuted handoff, with M3a supersession stated;
   operator decides push/PR/merge.
