# M3a cold-start check (recorded 2026-11-26)

**Verdict: NO M3A-ATTRIBUTABLE REGRESSION.** The absolute 150 ms p50 cap passes
in every run. The earlier "threshold breach" reading against the 2026-11-25 M1
baseline (29.534 ms) has been superseded by a controller-run, same-session A/B
on this host: the unmodified `main` control was marginally *slower* than the M3a
binary, so the >10% delta reflects a stale baseline recorded under different
host state, not a regression caused by icon resource 101. See
"Controller A/B resolution" below. The original M3a runs and the M1 baseline
are retained below as historical evidence; do not push the branch or open a PR
without the operator's instruction.

## Command and environment

Recorded: 2026-11-26 (local time `2026-11-26T18:07:48+07:00` at capture; bench
runs completed immediately before). Branch `feat/m3a-registry-menu`, HEAD
`6f60f7a`.

Command (every cargo invocation carries the pinned toolchain prefix):

```
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask bench-cold-start --launches 50 --binary target\release\bic-gui.exe
```

| Field | Value |
| --- | --- |
| CPU | AMD Ryzen 5 5600H with Radeon Graphics |
| Logical processors | 12 |
| OS | Microsoft Windows 11 Home Single Language (10.0.26200.0) |
| rustc | rustc 1.100.0 (0ef1bc386 2026-11-09), host x86_64-pc-windows-gnu |
| cargo | cargo 1.100.0 (3acc79c0c 2026-11-05) |
| Binary | `target\release\bic-gui.exe` (release build with icon resource 101) |

The harness is measurement-only (no CI gate) and uses 50 fresh launches, the
frozen `--request` custom form and `BIC_TRACE frame_present` nearest-rank
percentiles; see `docs/superpowers/2026-11-25-m1-cold-start-bench.md` for the
method and the M1 caveat that `frame_present` can be up to one frame earlier
than true compositor present. Page caches were not flushed (would require
elevation).

## Results

| Metric | M1 baseline (2026-11-25) | M3a run 1 (official) | M3a run 2 (repro check) |
| --- | ---: | ---: | ---: |
| Launches | 50 | 50 | 50 |
| p50 | 29.534 ms | **39.359 ms** (39359 us) | **36.908 ms** (36908 us) |
| p95 | 33.949 ms | 44.919 ms (44919 us) | 40.723 ms (40723 us) |
| Target p50 | 150 ms | 150 ms | 150 ms |
| Delta (p50 - target) | -120.466 ms | -110.641 ms | -113.092 ms |
| p50 delta vs M1 | — | +9.825 ms (**+33.27%**) | +7.374 ms (**+24.97%**) |
| p95 delta vs M1 | — | +15.385 ms (+52.09%) | +11.189 ms (+37.89%) |

Historical analysis (superseded by the same-session A/B below): 10%-above-baseline
ceiling `29.534 × 1.10 = 32.4874 ms`. Both M3a p50 values exceeded it (39.359 ms
and 36.908 ms), which triggered the stop condition at the time. Both p50 values
remained well below the 150 ms absolute target.

## Controller A/B resolution

The controller ran a controlled A/B on this same host, immediately back-to-back,
after the original readings above. Command form used (pinned toolchain prefix on
every cargo invocation, 50 launches per run):

```
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask bench-cold-start --launches 50 --binary D:\Project\built-in-compress\target\release\bic-gui.exe
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo xtask bench-cold-start --launches 50 --binary target\release\bic-gui.exe
```

| Run | Binary | p50 | p95 |
| --- | --- | ---: | ---: |
| CONTROL | unmodified `main` at `b7b0b38`, no icon resource — `D:\Project\built-in-compress\target\release\bic-gui.exe` | 37.517 ms (37517 us) | 42.257 ms (42257 us) |
| M3A | worktree binary with resource 101 — `target\release\bic-gui.exe` | 37.247 ms (37247 us) | 41.063 ms (41063 us) |

M3a is marginally faster than the control (p50 0.270 ms lower, p95 1.194 ms
lower) — within noise, and certainly not a regression attributable to the icon
resource. The M1 bench doc was restored with
`git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md` after each
A/B run, so the recorded M1 baseline was not clobbered.

## Gate interpretation

- 150 ms absolute p50 cap: **PASS** — all readings are far below 150 ms
  (historical M3a 39.359 / 36.908 ms; A/B control 37.517 ms, M3a 37.247 ms).
- >10% vs 2026-11-25 M1 baseline: **superseded** — that baseline was recorded
  under different host state; the same-session control is the valid comparison
  and shows no M3a-attributable regression.
- Verdict: **NO M3A-ATTRIBUTABLE REGRESSION**. Cold-start does not block the
  milestone; VM runtime checks remain operator-only.

## M1 evidence restoration

`cargo xtask bench-cold-start` rewrites
`docs/superpowers/2026-11-25-m1-cold-start-bench.md` unconditionally. After each
run the file was immediately restored with
`git checkout -- docs/superpowers/2026-11-25-m1-cold-start-bench.md`, and
`git status --porcelain` confirmed it is **not** modified. The only other
modified path listed was the controller-owned
`docs/superpowers/2026-11-26-m3a-sdd-ledger.md`, which this task did not touch.

Exact guard output after each bench run:

```
BENCH_EXITCODE=0
CHECKOUT_EXITCODE=0
 M docs/superpowers/2026-11-26-m3a-sdd-ledger.md
?? docs/superpowers/2026-11-26-m3a-vm-checklist.md
?? integrations/windows/README.md
```

No M1 bench doc appears in `git status --porcelain`; its 29.534 ms p50 baseline
remains intact in Git.
