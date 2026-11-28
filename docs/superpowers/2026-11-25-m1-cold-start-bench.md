# M1 GUI cold-start benchmark

Generated: 2026-11-25T08:55:32Z (UTC)

Command: `cargo xtask bench-cold-start --launches 50 --binary target\release\bic-gui.exe`

## Environment

| Field | Value |
| --- | --- |
| CPU | AMD64 Family 25 Model 80 Stepping 0, AuthenticAMD |
| Logical processors | 12 |
| OS / arch | windows / x86_64 |
| OS version | Microsoft Windows [Version 10.0.26200.8655] |
| rustc | rustc 1.100.0 (0ef1bc386 2026-11-09) |
| cargo | cargo 1.100.0 (3acc79c0c 2026-11-05) |

`rustc -Vv`:

```
rustc 1.100.0 (0ef1bc386 2026-11-09)
binary: rustc
commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a
commit-date: 2026-11-09
host: x86_64-pc-windows-gnu
release: 1.100.0
LLVM version: 23.1.5
```

## Method

- Each sample is a fresh `bic-gui` process launched with `BIC_TRACE=1` and a fixed minimal `--request` JSON (`"action":"custom"`, no paths), so no engine job competes with first-frame timing.
- The launcher parses `BIC_TRACE frame_present <n>us` from the child's stderr and stops the child at that checkpoint; a missing line is an error, never a dropped sample.
- p50/p95 are nearest-rank percentiles (`ceil(p*n) - 1`) over sorted samples; reported values are milliseconds.
- **“Cold” means a fresh process launch.** Page-cache state is recorded as-was and **not flushed**: invalidating caches requires elevated privileges on Windows. The timer starts at the top of `main()`, so loader work before `main()` is outside the measurement.
- **Frame-present caveat (Task 4 ruling):** `frame_present` is emitted by a 1 ms single-shot timer started at `frame_submit`; Slint 1.19.1 has no post-present hook. Values can therefore be up to one frame earlier than true compositor present; read p50 with that offset in mind.
- No CI gate: the 150 ms p50 target is printed with its delta but does not fail the command.

## Results

| Metric | Value |
| --- | --- |
| Launches | 50 |
| p50 | 29.534 ms (29534 us) |
| p95 | 33.949 ms (33949 us) |
| Target p50 | 150 ms |
| Delta (p50 - target) | -120.466 ms |
| Gate | measurement-only; no pass/fail assertion |

| Launch | `frame_present` (us) | ms |
| ---: | ---: | ---: |
| 1 | 31018 | 31.018 |
| 2 | 31352 | 31.352 |
| 3 | 30044 | 30.044 |
| 4 | 26703 | 26.703 |
| 5 | 29049 | 29.049 |
| 6 | 29918 | 29.918 |
| 7 | 28099 | 28.099 |
| 8 | 30362 | 30.362 |
| 9 | 28762 | 28.762 |
| 10 | 29297 | 29.297 |
| 11 | 28034 | 28.034 |
| 12 | 28352 | 28.352 |
| 13 | 28039 | 28.039 |
| 14 | 28739 | 28.739 |
| 15 | 31170 | 31.170 |
| 16 | 30763 | 30.763 |
| 17 | 32696 | 32.696 |
| 18 | 28940 | 28.940 |
| 19 | 31069 | 31.069 |
| 20 | 33788 | 33.788 |
| 21 | 30232 | 30.232 |
| 22 | 34191 | 34.191 |
| 23 | 33303 | 33.303 |
| 24 | 35292 | 35.292 |
| 25 | 27570 | 27.570 |
| 26 | 29287 | 29.287 |
| 27 | 29927 | 29.927 |
| 28 | 29432 | 29.432 |
| 29 | 28190 | 28.190 |
| 30 | 32603 | 32.603 |
| 31 | 30109 | 30.109 |
| 32 | 29258 | 29.258 |
| 33 | 33949 | 33.949 |
| 34 | 29724 | 29.724 |
| 35 | 29330 | 29.330 |
| 36 | 29462 | 29.462 |
| 37 | 31723 | 31.723 |
| 38 | 30736 | 30.736 |
| 39 | 29211 | 29.211 |
| 40 | 28970 | 28.970 |
| 41 | 28586 | 28.586 |
| 42 | 31771 | 31.771 |
| 43 | 28923 | 28.923 |
| 44 | 29525 | 29.525 |
| 45 | 28237 | 28.237 |
| 46 | 29534 | 29.534 |
| 47 | 28532 | 28.532 |
| 48 | 33560 | 33.560 |
| 49 | 30207 | 30.207 |
| 50 | 30222 | 30.222 |
