# M3a — Windows VM runtime acceptance checklist

**Authority:** spec `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md`
§8 and binding spec §8.1. **Companion:** `integrations/windows/README.md`.

**Operator note:** none of the steps below has been executed on the development
host. Every item is an unchecked runtime step for the operator to perform on a
clean Windows 11 VM; do not treat any of them as already verified here. The
development host performed offline structural tests and the cold-start bench
only (see `docs/superpowers/2026-11-26-m3a-cold-start-check.md`). No live
HKCR/HKLM writes or elevated registration occurred on this host.

Record the observed result for each item; any failed item stops M3a and is
escalated rather than silently worked around. Registration changes require a
new process/Explorer restart to take effect — restart between register,
unregister and re-register runs.

## Environment

- [ ] Provision a **clean Windows 11 VM** (no prior M3a registration or leftover
      `BuiltInCompress` / `Bic*` CommandStore keys) and place the built release
      `bic-gui.exe` from this branch in the intended install directory.
- [ ] Restart into that clean state so Explorer has cached no stale verb
      registration before the first check.

## Registration and menu presence

- [ ] From an **elevated** PowerShell 5.1 prompt, run
      `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\register.ps1 -InstallDir '<install>'`
      (admin token required for the machine-scope `HKLM` writes); confirm exit 0.
- [ ] **Restart Explorer** after registration
      (`Stop-Process -Name explorer -Force`; it restarts automatically) and
      confirm the shell has reloaded the verb entries.
- [ ] Right-click a `.pdf` file, open **Show more options**, and confirm the
      parent menu **Built-in Compress** appears.
- [ ] Repeat the menu-visibility check on the other supported extensions:
      `.jpg`, `.jpeg`, `.png`, `.webp` — all five supported extensions must
      show the parent.
- [ ] Right-click a `.zip` file and confirm the parent menu is **absent**
      (`AppliesTo` hides it on unsupported extensions).
- [ ] Confirm the parent shows the icon resolved from resource `-101` of
      `bic-gui.exe` (not a blank or fallback icon).
- [ ] Confirm the parent submenu contains exactly the **four verbs** in order:
      `To 500 KB`, `To 1 MB`, `To 2 MB`, `Custom…` (Unicode ellipsis).

## Invocation and behaviour

- [ ] Select **multiple supported files** and invoke one preset; with a
      trace/log of `bic-gui.exe` argv, confirm **all** selected paths arrive in
      a **single invocation**, appended as separate argv elements
      (`--preset 500k -- "p1" "p2" …`) — not one invocation per file and not a
      single quoted string (`MultiSelectModel = Player`, verb uses `%1`).
- [ ] Run each preset (`500k`, `1m`, `2m`) on a sample file and confirm the
      expected compressed output is produced and the **compact progress
      skeleton** (not the full GUI) is shown.
- [ ] Run **Custom…** and confirm the **full GUI** opens, with the selected
      path(s) pre-filled and no preset applied (bare `"%1"` argv form).
- [ ] Repeat a preset and Custom invocation on paths that contain **spaces and
      Unicode characters** (for example `C:\Bic 🚀\a file.pdf`) and confirm
      end-to-end success with the path intact.

## Large-selection probe (risk item)

- [ ] Probe a large selection and record the threshold: the shell command line
      approaches the **32,767-character `CreateProcess` limit** and legacy
      `Player` verbs cap at **100 items**. Confirm behaviour up to the cap, and
      note at what point (if any) invocation fails. If it fails, stop and
      escalate for an M3b request-JSON decision — do not silently change the
      M3a argv contract.

## Unregistration

- [ ] From an elevated prompt, run
      `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\integrations\windows\unregister.ps1 -InstallDir '<install>'`,
      confirm exit 0, then **restart Explorer** and confirm the parent menu and
      all four verbs are gone from previously supported files.
- [ ] Inspect the registry and confirm **no residue**: the parent
      `HKLM\SOFTWARE\Classes\*\shell\BuiltInCompress` and the four
      `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic*`
      children are absent, and no sibling/parent key was removed.
- [ ] Confirm the `bic-gui.exe` binary was not copied, moved, modified or
      removed by registration or unregistration.

## Handoff

- [ ] Attach the recorded observations (including the large-selection
      threshold and any failures) to the SDD ledger at handoff. Do not push the
      branch or open a PR without the operator's instruction.
