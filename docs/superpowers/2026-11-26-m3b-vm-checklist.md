# M3b — Windows VM runtime acceptance checklist

**Authority:** spec `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md`
§7 and §5–§6, and binding spec §8.1. **Supersedes:** runtime items 4–16 of
`docs/superpowers/2026-11-26-m3a-vm-checklist.md` as mapped below.
**Companion:** `integrations/windows/README.md`.

## Operator note — all items below are UNEXECUTED here

Nothing in this checklist was run on the development host. Every box is an
unchecked runtime step for the operator on a **clean Windows 11 VM**. This host
performed only offline structural/export/JSON/timing/A-B checks
(`docs/superpowers/2026-11-26-m3b-invoke-bench.md`,
`docs/superpowers/2026-11-26-m3b-cold-start-check.md`); no live registry write,
elevated registration, real-cert signing, package installation or VM check
occurred. Record the observed result for each item; any failure stops M3b and
is escalated, never silently worked around. Restart Explorer between register,
unregister and re-register runs; a locked DLL needs
`taskkill /f /im dllhost.exe`.

## M3a supersession map

| M3a items | Status in M3b | Reason |
| --- | --- | --- |
| 1–2 — clean VM provisioning and no stale `BuiltInCompress`/`Bic*` state; restart to clear Explorer cache | **Reused, not superseded** | Still prerequisites; see the Environment section below. |
| 3 — elevated PowerShell 5.1 registration of legacy verbs | **Reused in spirit; command changes** | M3b registers the sparse package instead of legacy HKCR/HKLM keys; use the elevated PowerShell 5.1 prompt and the new script pair. |
| 4–8 — legacy parent menu under **Show more options**, icon, five extensions, `.zip` absent, verb list | **Superseded** | The parent menu is now **top-level** and package-registered: check the Windows 11 modern menu directly, not “Show more options”. |
| 9–13 — argv invocation, multi-select, preset/Custom forms, spaces/Unicode, large-selection cap | **Superseded** | One 500-file selection now produces **one invocation carrying a single request JSON**; no raw paths in argv and no 32,767-character/`Player` cap path. |
| 14–16 — legacy unregistration residue and binary untouched | **Superseded** | Now check sparse-package residue and the ruled M3a→M3b transition (R3) instead of legacy `CommandStore` keys. |

All M3a items remain **unexecuted** on this host; the M3b checklist records
which have become obsolete rather than re-running them.

## Environment

- [ ] Provision a **clean Windows 11 VM** with no prior `BuiltInCompress`
      sparse package, no leftover M3a `BuiltInCompress`/`Bic*` CommandStore
      keys, and no stale Explorer verb cache.
- [ ] Place the built release artifacts in one install directory:
      `bic-gui.exe`, the stamped dev DLL
      `bic-win-shell-0.1.0-dev1.dll`, the stamped and signed `.msix`, the
      `Assets\` files with their exact casing, and the register/unregister and
      sign script pairs. Confirm no source file was copied or modified.
- [ ] Restart into that clean state before the first registration check.
- [ ] Use **PowerShell 5.1** (`powershell.exe`, not `pwsh`) for every script.

## Signing and registration (dev path, elevated)

- [ ] Generate/import the self-signed dev certificate with Subject exactly
      `CN=Ronggo` and confirm it is in `Cert:\CurrentUser\TrustedPeople` before
      registration; an unsigned or mis-signed package is expected to fail with
      `0x800B0109`.
- [ ] From an **elevated** PowerShell 5.1 prompt, run the dev pack/sign flow
      (`sign.ps1 -Mode dev`) and confirm the `.msix` is produced and signed;
      confirm `MakeAppx.exe`/`SignTool.exe` paths are supplied on this VM (both
      are absent on the development host — R13).
- [ ] Run `register-sparse.ps1` with the stamped manifest and the install
      directory as `-ExternalLocation` (`Add-AppxPackage -ExternalLocation`);
      confirm exit 0 and that no source file was changed.
- [ ] **Restart Explorer** (`Stop-Process -Name explorer -Force`) and confirm
      the shell has reloaded the sparse-package registration.
- [ ] Confirm the GUI process carries the package identity from the embedded
      `msix` resource and that it matches the identity manifest exactly
      (mismatch is `0x80073D54`).

## Top-level menu and verbs

- [ ] Right-click a `.pdf` file and confirm **Built-in Compress** appears in
      the **top-level** Windows 11 menu — **not** under “Show more options”.
- [ ] Repeat on `.jpg`, `.jpeg`, `.png`, `.webp`: all five supported extensions
      show the top-level parent.
- [ ] Right-click a `.zip` file and confirm the parent is **absent**.
- [ ] Confirm the parent renders the icon from resource `-101` of
      `bic-gui.exe`, not a blank or fallback icon.
- [ ] Confirm the parent submenu contains exactly four verbs, in this order:
      `To 500 KB`, `To 1 MB`, `To 2 MB`, `Custom…` (Unicode ellipsis).
- [ ] Confirm `GetToolTip` returns `E_NOTIMPL` (no tooltip) is acceptable and
      no crash occurs.

## Invocation and behaviour (request JSON, not argv)

- [ ] Select **500 files** and invoke one preset. Trace `bic-gui.exe` argv and
      `%TEMP%`: confirm **one** invocation, argv contains only
      `--request <file>` with **no raw selected paths**, and the single request
      JSON has `schema: 1`, `origin: "win-shell"`, the verb's action/target,
      `policy: "auto"`, and exactly 500 paths.
- [ ] Confirm the 500-file selection does not hit any legacy `Player` 100-item
      cap or `CreateProcess` 32,767-character limit (paths travel in the file).
- [ ] Run each preset (`500k`, `1m`, `2m`) and confirm the compressed output is
      written **beside the source**, not virtualized into package `LocalState`
      (`unvirtualizedResources` is present).
- [ ] Confirm presets show the **compact progress skeleton**, not the full GUI.
- [ ] Run **Custom…** and confirm the **full GUI** opens with the target
      prefilled (`show_custom_ui: true`, R5) and no preset applied.
- [ ] Repeat a preset and Custom on paths with **spaces and Unicode**
      (e.g. `C:\Bic 🚀\a file.pdf`) and confirm the path is intact end-to-end.
- [ ] Confirm `dllhost.exe` loads the surrogate without locking the DLL forever;
      if it does, record it and use the documented `taskkill /f /im dllhost.exe`
      dev-loop step.

## Defender / SmartScreen

- [ ] Confirm Windows Defender does not quarantine the signed package and that
      the install is recognized as signed. With the **dev** self-signed cert a
      SmartScreen reputation warning is expected: record it, do **not** bypass
      it. Release needs a public CA/EV cert and its real Subject passed via
      `--publisher` (R2).

## Unregistration, transition and residue (elevated)

- [ ] Run the Inno Setup installer (`setup.iss`) elevated and confirm it lays
      down the staged artifacts, runs the M3a `unregister.ps1` transition
      (R3), and completes the sparse registration.
- [ ] From an elevated prompt run `unregister-sparse.ps1 -PackageName
      BuiltInCompress`, confirm exit 0, **restart Explorer**, and confirm the
      top-level menu and all four verbs are gone.
- [ ] Confirm **no residue**: the sparse package is absent from
      `Get-AppxPackage`, no legacy `BuiltInCompress`/`Bic*` registry keys were
      left behind or introduced, and no sibling/parent key was removed.
- [ ] Run the Inno uninstall and confirm it reverses **both** the sparse
      registration and the M3a transition with no residue and no source-file
      changes.
- [ ] Confirm `bic-gui.exe` was not copied, moved, modified or removed by
      registration or unregistration.

## Out of scope

- ARM64 DLL/package and VM checks are explicitly deferred (R4) — not on this
  checklist.
- No live registration, elevated operations, real-cert signing or VM work is
  to be attempted on the development host (R10).

## Handoff

- [ ] Attach recorded observations (including any failure, the SmartScreen
      result and the 500-file trace) to the SDD ledger at handoff.
- [ ] Operator decides whether to push, open a PR or merge; this task does not.
