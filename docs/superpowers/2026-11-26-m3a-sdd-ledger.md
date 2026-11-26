# SDD ledger — plan: docs/superpowers/plans/2026-11-26-m3a-registry-menu.md

Worktree: `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3a-registry-menu`
Branch: `feat/m3a-registry-menu`
BASE for execution: `b7b0b38` (origin/main == local main; clean; 149 workspace tests green)
Specs: `docs/superpowers/specs/2026-11-26-m3a-registry-menu-design.md` (M3a authority) and
`docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (binding authority).
Execution method: subagent-driven (chosen by the human partner).

## Environment notes

- Every cargo command must begin with `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.
- Native OpenCode worktree creation produced a detached HEAD; branch `feat/m3a-registry-menu` was attached at `b7b0b38` before any commit.
- `windres.exe` verified at `C:\Strawberry\c\bin\windres.exe`; `-O coff` and `-F pe-x86-64` are supported targets per `--help`.
- Only Windows PowerShell 5.1 is installed (`powershell.exe`); there is no `pwsh`. Python 3.11.9 is available for one-time icon generation.
- `cargo xtask bench-cold-start` writes `docs/superpowers/2026-11-25-m1-cold-start-bench.md` unconditionally; that file must be restored after any M3a bench run.
- M1 baseline first frame: p50 29.534 ms / p95 33.949 ms (150 ms target).

## Controller rulings from design approval

1. **Ruling (O2):** exact top-level menu label is `"Built-in Compress"` (operator, verbatim). *Cost if wrong:* user-visible label contradicts the product name.
2. **Ruling:** children go under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell`, deviating from the brief's `HKLM\SOFTWARE\Classes\...`. *Cost if wrong:* subcommands do not resolve; evidence is a read-only `Test-Path` on this Win11 host, MS Learn's `SubCommands` example and real-world `.reg` files.
3. **Ruling:** verification = offline structural tests + icon validation + clean-VM checklist; no live registry writes or elevated registration on the operator's host. *Cost if wrong:* mutating the operator's machine or claiming unverified runtime success.
4. **Ruling:** icon resource compiled by invoking `windres.exe` from `build.rs`; no new crate.
5. **Ruling:** MS Learn documents `%1` as the standard placeholder, with extra selected paths appended as separate argv elements by the shell; use `%1`, never `%*`.
6. **Ruling:** legacy `Player` verbs cap at 100 items (MS Learn); the 32,767-character command-line risk is escalated in the VM checklist, not silently redesigned into an M3b contract.
7. **Ruling:** controller correction to spec §6 — validate resource 101 with `LoadLibraryEx` + `LoadImage(MAKEINTRESOURCE(101))` rather than `ExtractIconEx`, which can return a fallback icon when the resource is absent.
8. **Ruling:** spec written and committed at `7fc0746`; operator approved it before planning.

## Rulings made before execution

1. **Ruling:** the `.reg` test uses a Unicode install path containing a space (`D:\Bic 🚀`) so escaping is exercised. *Cost if wrong:* a path with spaces or Unicode silently breaks the menu.
2. **Ruling:** `unregister.ps1` does not require `bic-gui.exe` to exist. *Cost if wrong:* cleanup fails after uninstall removed the binary.
3. **Ruling:** PS 5.1 `.reg` output uses `Set-Content -Encoding Unicode` (UTF-16LE). *Cost if wrong:* `reg.exe import` rejects or misreads the payload.
4. **Ruling:** subagent `model` is omitted because the tool contract forbids setting it unless the operator asks for a specific model; agents inherit the session model.

## Pre-flight conflict scan

Cross-task rows (shared file or interface):

| Pair | What one produces / the other consumes | Finding |
|---|---|---|
| T1↔T2,T3 | Icon resource ID 101 / registry `Icon` string | Clean; path string is just text, no build coupling. |
| T2↔T3 | Exact five key paths from register payload / removal stubs | Clean; both pinned in spec §4 and task tests. |
| T2,T3↔T4 | Script interfaces / offline tests and docs | Clean; `-InstallDir`/`-RegFile` pinned in Interfaces blocks. |
| T1,T4↔bench | Release binary / icon test and cold-start check | Clean; bench restores M1 doc per T4 Step 3. |
| All↔frozen seams | No task edits `bic-core`, `bic-ipc`, `bic-cli`, schemas or exit codes | Clean; wasm/fmt gates guard regressions. |

Self-consistency rows (one per task):

| Task | Check |
|---|---|
| T1 | ICO has two entries; test asserts 32×32 and resource 101; windres flags verified. Clean. |
| T2 | Exact parent values, four command strings with `%1`, no COM/package text. Clean. |
| T3 | Five removal stubs; exactly five `[`-prefixed lines; no re-addition. Clean. |
| T4 | Docs pinned; bench restoration guard explicit; M3a results in a new doc. Clean. |

## Dispatch log

- (No tasks dispatched yet. Append one line per dispatch, review and ruling.)
