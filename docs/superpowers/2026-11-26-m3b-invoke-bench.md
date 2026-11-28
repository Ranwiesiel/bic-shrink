# M3b — `Invoke` timing harness

Generated: 2026-11-27T06:12:52Z (UTC)

Command: `cargo run -p bic-win-shell --example invoke_bench --release --features win-shell`

## Method

- A real STA COM apartment builds a real `IShellItemArray` of 500 unique temporary files through `SHParseDisplayName` + `SHCreateShellItemArrayFromIDLists`.
- `IExplorerCommand::Invoke` is called 100 times on the production `ExplorerCommand` (`bic.to1mb`, dev CLSID); each call is timed with `Instant`.
- **Every call is asserted to return `S_OK`**; a failure aborts the harness, it is never dropped as a sample.
- p50/p95 are nearest-rank percentiles (`ceil(p*n) - 1`) over sorted per-call microseconds.
- Request writing and the real `CreateProcessW` run on the production deferred-spawn worker, so the timed `Invoke` path is COM path collection alone. The harness stages a copy of itself as `bic-gui.exe` in the example's module directory and sets an inherited env var so the child exits immediately: **no engine job runs and no child processes linger**. It waits for queued spawns before cleanup.
- Request files are written to `%TEMP%` by the production path, then removed by the harness; the staged stub and the 500 source files are also removed. No residue is left behind.
- Measurement only: the 5 ms target is recorded, not silently retargeted. A p50 at or above target is escalated in the SDD ledger.

## Environment

| Field | Value |
| --- | --- |
| CPU | AMD64 Family 25 Model 80 Stepping 0, AuthenticAMD |
| Logical processors | 12 |
| OS / arch | windows / x86_64 |
| Staged GUI stub | `D:\Project\built-in-compress\target\release\examples\bic-gui.exe` |

## Results

| Metric | Value |
| --- | --- |
| Selection items | 500 |
| `Invoke` calls | 100 |
| Calls returning `S_OK` | 100/100 |
| p50 | 3.856 ms (3856 us) |
| p95 | 16.650 ms (16650 us) |
| Target p50 | < 5.0 ms |
| Result | PASS — p50 under 5 ms |

| Call | `Invoke` (us) | ms |
| ---: | ---: | ---: |
| 1 | 1558 | 1.558 |
| 2 | 1392 | 1.392 |
| 3 | 2047 | 2.047 |
| 4 | 1914 | 1.914 |
| 5 | 2149 | 2.149 |
| 6 | 2356 | 2.356 |
| 7 | 4802 | 4.802 |
| 8 | 3260 | 3.260 |
| 9 | 5067 | 5.067 |
| 10 | 4289 | 4.289 |
| 11 | 4023 | 4.023 |
| 12 | 3014 | 3.014 |
| 13 | 2231 | 2.231 |
| 14 | 2327 | 2.327 |
| 15 | 3277 | 3.277 |
| 16 | 3409 | 3.409 |
| 17 | 3984 | 3.984 |
| 18 | 3722 | 3.722 |
| 19 | 3103 | 3.103 |
| 20 | 4237 | 4.237 |
| 21 | 3638 | 3.638 |
| 22 | 2976 | 2.976 |
| 23 | 3035 | 3.035 |
| 24 | 2914 | 2.914 |
| 25 | 3463 | 3.463 |
| 26 | 3032 | 3.032 |
| 27 | 2996 | 2.996 |
| 28 | 3152 | 3.152 |
| 29 | 2699 | 2.699 |
| 30 | 6572 | 6.572 |
| 31 | 4854 | 4.854 |
| 32 | 4409 | 4.409 |
| 33 | 11590 | 11.590 |
| 34 | 5602 | 5.602 |
| 35 | 3489 | 3.489 |
| 36 | 4364 | 4.364 |
| 37 | 4016 | 4.016 |
| 38 | 4034 | 4.034 |
| 39 | 4535 | 4.535 |
| 40 | 3686 | 3.686 |
| 41 | 4492 | 4.492 |
| 42 | 3760 | 3.760 |
| 43 | 4974 | 4.974 |
| 44 | 4490 | 4.490 |
| 45 | 9130 | 9.130 |
| 46 | 4164 | 4.164 |
| 47 | 4412 | 4.412 |
| 48 | 3024 | 3.024 |
| 49 | 2924 | 2.924 |
| 50 | 3639 | 3.639 |
| 51 | 4145 | 4.145 |
| 52 | 3188 | 3.188 |
| 53 | 4069 | 4.069 |
| 54 | 7945 | 7.945 |
| 55 | 5769 | 5.769 |
| 56 | 4264 | 4.264 |
| 57 | 3512 | 3.512 |
| 58 | 3198 | 3.198 |
| 59 | 3915 | 3.915 |
| 60 | 3113 | 3.113 |
| 61 | 3081 | 3.081 |
| 62 | 4684 | 4.684 |
| 63 | 40810 | 40.810 |
| 64 | 4807 | 4.807 |
| 65 | 3756 | 3.756 |
| 66 | 3255 | 3.255 |
| 67 | 3316 | 3.316 |
| 68 | 3453 | 3.453 |
| 69 | 3354 | 3.354 |
| 70 | 3192 | 3.192 |
| 71 | 3129 | 3.129 |
| 72 | 3246 | 3.246 |
| 73 | 4186 | 4.186 |
| 74 | 16650 | 16.650 |
| 75 | 3061 | 3.061 |
| 76 | 3819 | 3.819 |
| 77 | 5264 | 5.264 |
| 78 | 20013 | 20.013 |
| 79 | 3968 | 3.968 |
| 80 | 3754 | 3.754 |
| 81 | 4531 | 4.531 |
| 82 | 3013 | 3.013 |
| 83 | 4792 | 4.792 |
| 84 | 3860 | 3.860 |
| 85 | 3502 | 3.502 |
| 86 | 4653 | 4.653 |
| 87 | 4104 | 4.104 |
| 88 | 4209 | 4.209 |
| 89 | 3638 | 3.638 |
| 90 | 11616 | 11.616 |
| 91 | 4689 | 4.689 |
| 92 | 3856 | 3.856 |
| 93 | 3949 | 3.949 |
| 94 | 32245 | 32.245 |
| 95 | 4126 | 4.126 |
| 96 | 3569 | 3.569 |
| 97 | 19010 | 19.010 |
| 98 | 6731 | 6.731 |
| 99 | 82516 | 82.516 |
| 100 | 5491 | 5.491 |
