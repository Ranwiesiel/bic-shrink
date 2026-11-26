# M3a cold-start check (recorded 2026-11-26)

**Verdict: THRESHOLD BREACH — STOP FOR INVESTIGATION.** The 150 ms p50 cap was
not breached, but the measured p50 is **more than 10% above the M1 baseline** in
two consecutive runs. This is **not** recorded as "no regression". Escalate to
the controller / operator before the milestone can be accepted; do not push the
branch or open a PR.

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

10%-above-baseline ceiling: `29.534 × 1.10 = 32.4874 ms`. Both M3a p50 values
exceed it (39.359 ms and 36.908 ms), so the >10% stop condition is triggered;
the deviation is reproducible across two runs, not a single outlier. Both p50
values remain well below the 150 ms absolute target.

## Gate interpretation

- 150 ms absolute p50 cap: **PASS** (39.359 ms / 36.908 ms, both far below).
- >10% vs M1 baseline stop condition: **FAIL** — investigation required.
- Recorded outcome: **threshold breach; milestone paused pending investigation**.
  No claim of "no regression" is made.

Resource embedding adds no startup work by design (the PE resource directory
is mapped, not executed), so the shift is more likely environmental (host load,
page-cache state at run time, or a difference in the measured binary's build
conditions) than caused by icon resource 101. This is a hypothesis only — it
has **not** been established here. The controller/operator should decide whether
to re-bench on a quiet host or with caches controlled, and whether to treat the
10% rule as a hard gate for M3a before accepting the milestone.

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
