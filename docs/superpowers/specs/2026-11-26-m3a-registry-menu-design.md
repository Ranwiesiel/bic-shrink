# M3a — Windows Legacy Registry Context Menu — Design Specification

**Status:** Draft for review
**Date:** 2026-11-26
**Owners:** Windows track + core (Ronggo)
**Branch:** `feat/m3a-registry-menu` (off `main` at `b7b0b38`)
**Base:** `b7b0b38109854a4bd50cca14a76f75ef44b67cc2` (clean; 149 workspace tests green)

**Authority.** This document is subordinate to
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (the binding
spec), especially §3.1, §3.2, §8.1, §9.2, §12 and §13. It refines the M3a row
only. Where it is silent, the binding spec governs. It changes no frozen
contract: `bic_ipc::Request`, `JobReport`, `SCHEMA`, exit codes, output naming
and the `bic-gui` argv forms are untouched. M2 (Nautilus/Arch) and the
collaborator's DMS plugin are the Linux track and out of scope.

---

## 1. What M3a is

A static Windows registry context menu that launches the existing `bic-gui`
binary through the frozen argv contract, with no COM, no package identity, no
signing and no sparse package. Its exit criterion is the binding spec's M3a
row: **right-click works in "Show more options" on a clean Win11 VM**.

**In scope:** one `HKCR` parent verb with four subcommands; registry
registration/unregistration scripts parameterized by install directory; an
icon resource with ID 101 embedded in `bic-gui.exe`; offline structural tests
of the registry payload; a clean-VM acceptance checklist.

**Not in M3a:** `IExplorerCommand`, `DllGetClassObject`, `Add-AppxPackage`,
`AppxManifest.xml`, signing, SmartScreen/Defender handling, ARM64 dual
packages, GUID stamping, a `bic-win-shell` crate, any change to `bic-core`,
the CLI, schemas, exit codes or the `bic_ipc` wire contract. Cloud/network
code stays out; custom-path handling remains offline and local.

## 2. Recorded rulings and verified findings

These settle questions the binding spec or the operator's brief left open.
They are inputs to the plan, not things to re-decide during implementation.

| # | Ruling / finding | Consequence |
|---|---|---|
| R1 | **O2 resolved: the exact top-level menu label is `"Built-in Compress"`** (operator ruling, verbatim). | Parent `MUIVerb` uses that string in script, tests and docs. "Built-in" is the accepted brand; no OS-affiliation workaround. |
| R2 | **CommandStore children go under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell`**, not the brief's `HKLM\SOFTWARE\Classes\Explorer\CommandStore\shell`. | Evidence: on this Win11 host the `Classes` key does not exist while the `CurrentVersion` key does and contains Windows verbs; MS Learn's `SubCommands` example and all observed real-world `.reg` files use `CurrentVersion`. The deviation from the brief is recorded here rather than made silently. |
| R3 | **Verification is offline structural tests + icon validation + a clean-VM checklist.** No writes to the operator's live HKCR/HKLM, no elevated registration on this host. | `-RegFile` mode is the test seam; a clean Win11 VM check remains an explicit handoff item. |
| R4 | **Icon resource is compiled by invoking `windres.exe` from `build.rs`** (operator-approved approach). | No new crate. `windres.exe` is present at `C:\Strawberry\c\bin\windres.exe`; an env override and PATH lookup are supported, with a clear error if absent. |
| R5 | **Command strings use `%1`, not `%*`.** | MS Learn documents `%1` as the standard placeholder; PeaZip's real Win11 `Player` registrations use `"%1"`. The shell appends each further selected path as a separate argv element, yielding exactly `--preset 500k -- "p1" "p2" …` and never a single quoted string. |
| R6 | **MS Learn: legacy `Player` verbs cap at 100 items.** | A large selection can approach the 32,767-character `CreateProcess` limit. Recorded as a risk and escalated, not silently redesigned into the M3b request-JSON contract. |
| R7 | **Only Windows PowerShell 5.1 is installed** (`powershell.exe`; no `pwsh`). | Scripts and the offline test must be 5.1-compatible; generated `.reg` files use UTF-16LE (`Set-Content -Encoding Unicode`). |
| R8 | **Work happens on branch `feat/m3a-registry-menu` in an isolated worktree**, with the SDD ledger preserved under `docs/superpowers/` at handoff. | Matches the M1 convention. |

Sources for R2/R5/R6: MS Learn *Creating Shortcut Menu Handlers*
(`windows/win32/shell/context-menu-handlers`) and *Extending Shortcut Menus*
(`windows/win32/shell/context`); real-world `.reg` registrations from
`peazip/PeaZip`, `filebot/plugins` and `geocine/remeta`; read-only
`Test-Path` checks on this Win11 host.

## 3. Architecture and file layout

```
integrations/windows/
  assets/bic.ico                    original icon, 16×16 and 32×32 images
  shell.rc                          `101 ICON "assets/bic.ico"`
  register.ps1                      parameterized registry writer
  unregister.ps1                    exact inverse of register.ps1
  README.md                         install usage + VM checklist pointer
  tests/registration.test.ps1       offline structural assertions (PS 5.1)
crates/bic-gui/build.rs             + Windows-only resource compile branch
docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md   this spec
docs/superpowers/plans/2026-11-26-m3a-registry-menu.md          plan
docs/superpowers/2026-11-26-m3a-vm-checklist.md                 VM checklist
docs/superpowers/2026-11-26-m3a-sdd-ledger.md                   preserved ledger
```

The shell shims stay thin: **no `bic-core` link, no compression logic, no
parsing of PDFs or bytes** in any script or resource file. Registration writes
only registry entries; it never copies, moves or modifies a binary. `bic-gui`
source remains platform-neutral — the only Rust change is the conditional
resource branch in its existing `build.rs`. No COM DLL is added.

`HKCR` is a merged view of `HKCU\Software\Classes` and
`HKLM\SOFTWARE\Classes`, so the scripts write the machine view at
`HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress`; Explorer presents it through
`HKCR`. The four children are written once under the R2 CommandStore path.

## 4. Registry contract

Parent key — `HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress`:

| Name | Type | Value |
|---|---|---|
| `(Default)` | REG_SZ | not set |
| `MUIVerb` | REG_SZ | `Built-in Compress` |
| `Icon` | REG_SZ | `<install>\bic-gui.exe,-101` |
| `SubCommands` | REG_SZ | `Bic500kb;Bic1mb;Bic2mb;BicCustom` |
| `MultiSelectModel` | REG_SZ | `Player` |
| `AppliesTo` | REG_SZ | `System.FileExtension:=.pdf OR System.FileExtension:=.jpg OR System.FileExtension:=.jpeg OR System.FileExtension:=.png OR System.FileExtension:=.webp` |

Children — `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\<verb>`:

| Verb ID | `MUIVerb` | `command` default value |
|---|---|---|
| `Bic500kb` | `To 500 KB` | `"<install>\bic-gui.exe" --preset 500k -- "%1"` |
| `Bic1mb` | `To 1 MB` | `"<install>\bic-gui.exe" --preset 1m -- "%1"` |
| `Bic2mb` | `To 2 MB` | `"<install>\bic-gui.exe" --preset 2m -- "%1"` |
| `BicCustom` | `Custom…` | `"<install>\bic-gui.exe" "%1"` |

`MultiSelectModel = Player` is mandatory: without it a legacy verb defaults
to `Document` and is invoked once per file, degrading the batch into N
independent runs. `AppliesTo` hides the menu on unsupported extensions.
`<install>` is the operator-supplied install directory containing
`bic-gui.exe`; it is validated before any write.

## 5. Invocation flow

A right-click on a supported file shows one parent submenu with four verbs.
Selecting a preset invokes `bic-gui` once with the paths appended as an argv
array:

```
"bic-gui.exe" --preset 500k -- "C:\……\a.pdf" "C:\……\b.png" …
```

Custom invokes bare paths:

```
"bic-gui.exe" "C:\……\a.pdf" "C:\……\b.png" …
```

These are exactly the frozen M1 forms in binding §3.2. `parse_preset`
requires at least one path after `--`; bare paths map to `Launch::Custom`.
Preset verbs therefore open the compact progress skeleton; Custom opens the
full GUI. No new request-JSON path is introduced in M3a.

## 6. Icon resource embedding

`crates/bic-gui/build.rs` keeps its existing Slint compile step and gains a
Windows-only branch:

1. Read `CARGO_CFG_TARGET_OS`; on non-Windows, do nothing.
2. Locate `windres`: `BIC_WINDRES` env var → `WINDRES` env var → `windres`
   on PATH → common MinGW/Git-for-Windows install locations. Fail with a
   message naming all attempted locations if none is found.
3. Run `<windres> -i ../../integrations/windows/shell.rc -o <OUT_DIR>/shell.o
   -O coff -F pe-x86-64` (or the verified equivalent for the GNU target).
4. Emit `cargo:rustc-link-arg=<OUT_DIR>/shell.o` and
   `cargo:rerun-if-changed` for `shell.rc` and `bic.ico`, plus
   `cargo:rerun-if-env-changed=BIC_WINDRES`.

The resource ID is 101, so the registry icon string resolves as
`<install>\bic-gui.exe,-101`. Validation is offline: after
`cargo build --release -p bic-gui`, a PowerShell check P/Invokes
`LoadLibraryEx(..., LOAD_LIBRARY_AS_DATAFILE)` on the exe and
`LoadImage(MAKEINTRESOURCE(101), IMAGE_ICON)` on that module, requiring a
non-null handle; `bic.ico` itself must load via `System.Drawing.Icon`.
*Superseded wording:* an earlier draft named `ExtractIconEx` with resource
index `-101`. That method is no longer authoritative because it can return a
fallback icon when resource 101 is absent; the `LoadLibraryEx` + `LoadImage`
method above is the ruled validation (see the plan's Global Constraints).

## 7. Script interface

Both scripts accept `-InstallDir <path>` (required) and `-RegFile <path>`
(optional):

- `-RegFile` writes a Windows Registry Editor 5.00 file in UTF-16LE and
  performs **no** registry writes. This is the offline test seam.
- Without `-RegFile`, `register.ps1` writes only the entries in §4, and
  `unregister.ps1` removes exactly those keys and values — no residue, no
  sibling keys, no binary operations.
- `register.ps1` validates that `<InstallDir>\bic-gui.exe` exists before
  acting; `unregister.ps1` does **not** require the binary, so cleanup still
  works after an uninstall has removed it. Both escape backslashes, quotes
  and Unicode correctly in `.reg` output.
- Elevated execution is never performed on the operator's host; the scripts
  document that machine-scope registration needs an administrator token on
  the VM.

## 8. Testing and verification

- `tests/registration.test.ps1` (PS 5.1, no external modules) invokes
  `register.ps1 -RegFile`, reads the UTF-16LE result, and asserts: the parent
  key path and all five values; exactly the four child verb IDs under the R2
  CommandStore path with exact `MUIVerb` and `command` strings; correct
  escaping for an install path containing spaces and Unicode; and the absence
  of COM/package GUID keys or file-copy commands. A second block asserts
  `unregister.ps1 -RegFile` emits removal stubs only for our keys.
- Icon validation per §6.
- `cargo test --workspace`, `cargo fmt --all -- --check`, and
  `cargo check -p bic-core --target wasm32-unknown-unknown` must pass; no
  engine or contract file is expected to change.
- Re-run the 50-launch cold-start bench and record p50 against M1's
  29.534 ms baseline. Resource embedding adds no startup work; a p50 over
  150 ms or a >10% regression triggers investigation before handoff.
  Measurement-only, no CI gate.
- `docs/superpowers/2026-11-26-m3a-vm-checklist.md` lists the runtime steps
  that cannot be done here: clean Win11 VM, elevated register, Explorer
  restart, menu visibility on supported/unsupported extensions, four verbs,
  multi-select single-invocation check, preset output and compact skeleton,
  Custom full GUI, spaces/Unicode paths, large-selection command-line probe,
  and unregistration residue check.

## 9. Risks and deferred items

| Risk / deferral | Handling |
|---|---|
| 32,767-char `CreateProcess` limit; legacy `Player` caps at 100 items | Record and escalate (R6). Probe on the VM; if a large selection fails, escalate for an M3b request-JSON decision. Do **not** silently change the M3a contract. |
| Explorer caches verb registration | VM checklist restarts Explorer after register/unregister. |
| `AppliesTo` on mixed-extension multi-select | VM checklist exercises a mixed selection; result recorded. |
| No runtime verification on this host | R3: offline tests plus explicit VM checklist at handoff. |
| `windres` not found on another build host | `BIC_WINDRES` override and actionable error; documented in `README.md`. |
| PS 5.1 `.reg` encoding/escaping | UTF-16LE output asserted by the offline test. |

## 10. Files and ownership

| Area | Files | Owner |
|---|---|---|
| Integration | `integrations/windows/**` | Ronggo |
| GUI build | `crates/bic-gui/build.rs` | Ronggo |
| Docs | this spec, plan, VM checklist, ledger | Ronggo |
| Frozen seams | `crates/bic-core/**`, `crates/bic-ipc/**`, `crates/bic-cli/**`, schemas, exit codes | untouched |

No dependency is added, so `Cargo.lock` is not expected to change. Branch is
not pushed and no PR is opened without the operator's explicit instruction.

## 11. Acceptance criteria

1. Four verbs appear under the `"Built-in Compress"` parent on supported
   extensions only, with icon resource `-101` resolving on the built exe.
2. Multi-select passes **all** selected paths in a single `bic-gui`
   invocation (`Player` model).
3. Each preset produces the expected compressed output and compact progress
   skeleton; Custom opens the full GUI.
4. Paths containing spaces and Unicode work end to end.
5. Unregistration leaves no residue.
6. Offline registry tests pass; workspace tests, fmt and wasm gate stay green;
   cold-start p50 shows no regression.
7. Spec, plan, VM checklist and preserved SDD ledger are committed; the
   operator decides push/PR and integration.
