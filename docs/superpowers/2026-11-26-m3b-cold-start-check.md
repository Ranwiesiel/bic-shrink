# M3b — same-session A/B GUI cold-start check

**Authority:** spec `docs/superpowers/specs/2026-11-26-m3b-modern-menu-design.md` §7
and binding spec §12. **Companion (superseded baseline):**
`docs/superpowers/2026-11-25-m1-cold-start-bench.md`.

**Rule:** both binaries were built and measured **in this one session on this
host, back-to-back**. The stale 2026-11-25 M1 baseline (p50 29.534 ms) is
**not** used as a regression comparator; it is only the historical document
that `cargo xtask bench-cold-start` rewrites and that was restored after each
run.

## Method

1. Temporary **detached** worktree created from `78d7ccd` at
   `C:\Users\RonggoW\AppData\Local\Temp\opencode\bic-m3b-control` with
   `git worktree add --detach <path> 78d7ccd`.
2. Control release binary built there with the pinned cargo prefix:
   `cargo build --release -p bic-gui` → exit 0.
3. From this M3b worktree, with the pinned prefix:
   `cargo xtask bench-cold-start --launches 50 --binary C:\Users\RonggoW\AppData\Local\Temp\opencode\bic-m3b-control\target\release\bic-gui.exe`.
4. `git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md`
   immediately after the control run.
5. M3b release binary built here with the pinned prefix:
   `cargo build --release --workspace` → exit 0. Same bench command with
   `--binary C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu\target\release\bic-gui.exe`.
6. `git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md`
   immediately after the M3b run.
7. Temporary control worktree removed with
   `git worktree remove <that path>`; exit 0. No main-branch or other-branch
   modification; no push, PR or merge.

Every cargo command in this check started with
`$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu';`.

The two bench invocations use the same `xtask` code, the same fixed minimal
`--request` JSON, the same 50-launch count and the same host. “Cold” means a
fresh process launch; page caches were not flushed (that needs elevation here).
The timer is the child's `BIC_TRACE frame_present <n>us` checkpoint, which a
1 ms single-shot timer emits — values can be up to one frame earlier than true
compositor present. p50/p95 are nearest-rank percentiles. There is no CI gate.

## Environment (same host for both runs)

| Field | Value |
| --- | --- |
| CPU | AMD64 Family 25 Model 80 Stepping 0, AuthenticAMD |
| Logical processors | 12 |
| OS / arch | windows / x86_64 |
| OS version | Microsoft Windows [Version 10.0.26200.8655] |
| rustc | rustc 1.100.0 (0ef1bc386 2026-11-09) |
| cargo | cargo 1.100.0 (3acc79c0c 2026-11-05) |
| Toolchain | `stable-x86_64-pc-windows-gnu` |
| Release profile | `lto = "fat"`, `codegen-units = 1`, `panic = "unwind"`, `strip = "symbols"` (both binaries) |

## Results

| Metric | Control — `78d7ccd` | M3b — `1e0f986` + Task 7 worktree | Delta (M3b − control) |
| --- | ---: | ---: | ---: |
| Launches | 50 | 50 | — |
| p50 | **33.055 ms** (33055 us) | **31.355 ms** (31355 us) | **−1.700 ms** (−1700 us, −5.14 %) |
| p95 | **41.448 ms** (41448 us) | **34.341 ms** (34341 us) | **−7.107 ms** (−7107 us, −17.15 %) |

The M3b GUI is *faster* than the control on this host at both percentiles;
there is no measured cold-start regression. The control is `main` at `78d7ccd`
(M3a merged, no R5 field and no package-identity resource); the M3b binary
contains the R5 additive request field and the side-by-side `msix` identity
resource. Differences are small relative to run-to-run variation on a shared
host, so these numbers are evidence of “no regression here”, not a claim about
all hardware. No stale M1 baseline was used in any comparison.

## Captured command output (verbatim, trimmed to the report lines)

Control:

```
bench-cold-start: 50 fresh launches of C:\Users\RonggoW\AppData\Local\Temp\opencode\bic-m3b-control\target\release\bic-gui.exe
p50: 33.055 ms (33055 us)
p95: 41.448 ms (41448 us)
target p50: 150 ms; delta (p50 - target): -116.945 ms
measurement-only: no CI gate; command succeeds regardless of the delta
wrote C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu\docs/superpowers/2026-11-25-m1-cold-start-bench.md
```

M3b:

```
bench-cold-start: 50 fresh launches of C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu\target\release\bic-gui.exe
p50: 31.355 ms (31355 us)
p95: 34.341 ms (34341 us)
target p50: 150 ms; delta (p50 - target): -118.645 ms
measurement-only: no CI gate; command succeeds regardless of the delta
wrote C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu\docs/superpowers/2026-11-25-m1-cold-start-bench.md
```

## Restoration and residue

- `git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md` was run
  after **each** bench; final `git status --porcelain` does not list that file.
  The per-launch tables the tool writes there were therefore transient by
  design and are not retained in this A/B doc.
- The temporary control worktree is removed; `git worktree list` shows only the
  pre-existing worktrees plus this one.
- No registration, elevated operation, signing or VM check was performed as
  part of this A/B; see `docs/superpowers/2026-11-26-m3b-vm-checklist.md` for
  the unexecuted runtime handoff.
