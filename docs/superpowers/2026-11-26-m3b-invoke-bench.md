# M3b — `Invoke` timing harness

Generated: 2026-11-26T13:59:56Z (UTC)

Command: `cargo run -p bic-win-shell --example invoke_bench --release`

## Method

- A real STA COM apartment builds a real `IShellItemArray` of 500 unique temporary files through `SHParseDisplayName` + `SHCreateShellItemArrayFromIDLists`.
- `IExplorerCommand::Invoke` is called 100 times on the production `ExplorerCommand` (`bic.to1mb`, dev CLSID); each call is timed with `Instant`.
- **Every call is asserted to return `S_OK`**; a failure aborts the harness, it is never dropped as a sample.
- p50/p95 are nearest-rank percentiles (`ceil(p*n) - 1`) over sorted per-call microseconds.
- The GUI launch is the real `CreateProcessW` spawn path. The harness stages a copy of itself as `bic-gui.exe` in the example's module directory and sets an inherited env var so the child exits immediately: **no engine job runs and no child processes linger**, but process creation is real.
- Request files are written to `%TEMP%` by the production path, then removed by the harness; the staged stub and the 500 source files are also removed. No residue is left behind.
- Measurement only: the 5 ms target is recorded, not silently retargeted. A p50 at or above target is escalated in the SDD ledger.

## Environment

| Field | Value |
| --- | --- |
| CPU | AMD64 Family 25 Model 80 Stepping 0, AuthenticAMD |
| Logical processors | 12 |
| OS / arch | windows / x86_64 |
| Staged GUI stub | `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m3b-modern-menu\target\release\examples\bic-gui.exe` |

## Results

| Metric | Value |
| --- | --- |
| Selection items | 500 |
| `Invoke` calls | 100 |
| Calls returning `S_OK` | 100/100 |
| p50 | 10.897 ms (10897 us) |
| p95 | 13.210 ms (13210 us) |
| Target p50 | < 5.0 ms |
| Result | **FAIL — p50 at or above 5 ms; record the number and escalate in the SDD ledger; do not retarget** |

| Call | `Invoke` (us) | ms |
| ---: | ---: | ---: |
| 1 | 48479 | 48.479 |
| 2 | 8868 | 8.868 |
| 3 | 10482 | 10.482 |
| 4 | 10301 | 10.301 |
| 5 | 13599 | 13.599 |
| 6 | 9957 | 9.957 |
| 7 | 10995 | 10.995 |
| 8 | 10669 | 10.669 |
| 9 | 9538 | 9.538 |
| 10 | 9021 | 9.021 |
| 11 | 8535 | 8.535 |
| 12 | 9280 | 9.280 |
| 13 | 10190 | 10.190 |
| 14 | 10233 | 10.233 |
| 15 | 10529 | 10.529 |
| 16 | 10287 | 10.287 |
| 17 | 10418 | 10.418 |
| 18 | 11048 | 11.048 |
| 19 | 11889 | 11.889 |
| 20 | 11217 | 11.217 |
| 21 | 12284 | 12.284 |
| 22 | 11122 | 11.122 |
| 23 | 12693 | 12.693 |
| 24 | 9745 | 9.745 |
| 25 | 11435 | 11.435 |
| 26 | 11228 | 11.228 |
| 27 | 10897 | 10.897 |
| 28 | 11188 | 11.188 |
| 29 | 10286 | 10.286 |
| 30 | 10413 | 10.413 |
| 31 | 10193 | 10.193 |
| 32 | 8868 | 8.868 |
| 33 | 11005 | 11.005 |
| 34 | 10069 | 10.069 |
| 35 | 9876 | 9.876 |
| 36 | 9029 | 9.029 |
| 37 | 9854 | 9.854 |
| 38 | 9517 | 9.517 |
| 39 | 9932 | 9.932 |
| 40 | 10368 | 10.368 |
| 41 | 9676 | 9.676 |
| 42 | 9498 | 9.498 |
| 43 | 9673 | 9.673 |
| 44 | 7947 | 7.947 |
| 45 | 9221 | 9.221 |
| 46 | 20447 | 20.447 |
| 47 | 8865 | 8.865 |
| 48 | 9633 | 9.633 |
| 49 | 10330 | 10.330 |
| 50 | 11073 | 11.073 |
| 51 | 10084 | 10.084 |
| 52 | 10001 | 10.001 |
| 53 | 12575 | 12.575 |
| 54 | 11523 | 11.523 |
| 55 | 13210 | 13.210 |
| 56 | 12447 | 12.447 |
| 57 | 11374 | 11.374 |
| 58 | 11291 | 11.291 |
| 59 | 10689 | 10.689 |
| 60 | 10504 | 10.504 |
| 61 | 10426 | 10.426 |
| 62 | 10470 | 10.470 |
| 63 | 14161 | 14.161 |
| 64 | 10514 | 10.514 |
| 65 | 12053 | 12.053 |
| 66 | 11048 | 11.048 |
| 67 | 11429 | 11.429 |
| 68 | 11650 | 11.650 |
| 69 | 10046 | 10.046 |
| 70 | 10157 | 10.157 |
| 71 | 11929 | 11.929 |
| 72 | 13135 | 13.135 |
| 73 | 11777 | 11.777 |
| 74 | 11189 | 11.189 |
| 75 | 11294 | 11.294 |
| 76 | 12675 | 12.675 |
| 77 | 11488 | 11.488 |
| 78 | 12706 | 12.706 |
| 79 | 11290 | 11.290 |
| 80 | 12206 | 12.206 |
| 81 | 11584 | 11.584 |
| 82 | 11111 | 11.111 |
| 83 | 11486 | 11.486 |
| 84 | 11215 | 11.215 |
| 85 | 12735 | 12.735 |
| 86 | 11312 | 11.312 |
| 87 | 10983 | 10.983 |
| 88 | 11017 | 11.017 |
| 89 | 11287 | 11.287 |
| 90 | 11742 | 11.742 |
| 91 | 11729 | 11.729 |
| 92 | 10619 | 10.619 |
| 93 | 12210 | 12.210 |
| 94 | 11000 | 11.000 |
| 95 | 9804 | 9.804 |
| 96 | 13333 | 13.333 |
| 97 | 10346 | 10.346 |
| 98 | 10276 | 10.276 |
| 99 | 9661 | 9.661 |
| 100 | 9870 | 9.870 |
