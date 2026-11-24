# SDD ledger — plan: docs/superpowers/plans/2026-11-23-m0-engine-and-cli.md

Spec: `docs/superpowers/specs/2026-11-23-built-in-compress-design.md` (read; binding authority)
Worktree: `C:\Users\RonggoW\.local\share\opencode\worktree\ad00f6\feat-m0-engine` (detached HEAD, native tool managed)
Plan corrected and committed as `5b3048a` before any implementation dispatch.

## Environment notes

- No Rust toolchain existed on this machine. rustup 1.100.0 installed with `--no-modify-path`,
  minimal profile, host `stable-x86_64-pc-windows-gnu` (MSVC has no linker installed;
  Strawberry's gcc/g++/cmake/nasm are on PATH and satisfy the GNU target).
- Targets installed: `x86_64-pc-windows-gnu`, `wasm32-unknown-unknown`.
- `C:\Users\RonggoW\.cargo\bin` was added to the **user** PATH, but shells in this session
  do not inherit it. Every shell command must begin with:
  `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'; cargo ...`
  The second variable is required because a toolchain file with literal `channel = "stable"`
  resolves to the MSVC host (no linker here), while `RUSTUP_TOOLCHAIN` overrides it.
  Both instructions MUST be carried into implementer dispatches.
- Baseline: repo clean, no code yet, only two docs commits. No test suite to run.

## Pre-flight conflict scan

Cross-task rows (shared file or interface):

| Pair | What one produces / the other consumes | Finding |
|---|---|---|
| T1↔T2 | workspace deps / `bic-ipc` + `bic-core` contract types | `serde` is in `[workspace.dependencies]` but each crate must opt in. Ruled: T2 adds `serde = { workspace = true, features = ["derive"] }` to `bic-core/Cargo.toml`. |
| T1↔T5 | `rust-toolchain.toml` / wasm purity gate | Plan pins `channel="stable"` + wasm target. Host is GNU; target installed. No conflict. |
| T2↔T4 | `Class` created in `policy.rs` / completed in T4 | T4 must preserve the variant names and serde derives from T2. Noted in T4 dispatch. |
| T3↔T4 | `Probe` + `Default` / `classify(Probe,...)` | `Probe` originally lacked `Default`; plan fixed at T3. No remaining gap. |
| T4↔T9 | `is_graphic_like` / PNG palette gating | Plan originally declared it in both tasks; fixed — single definition in T4, imported by T9. |
| T5↔T6 | `search.rs` first pass / same file second pass | Numeric constants in T5/T6 tests were ~100× too small for the stated model. Fixed in `5b3048a`. |
| T5↔T8 | `SizeProbe` trait / `ImageProbe impl SizeProbe` | Signature matches. No gap. |
| T6↔T13 | `SearchError::Infeasible` / exit code 4 | Mapping specified in T12/T13. No gap. |
| T7↔T8 | `Rgb8Image` (T4) + `Decoded` (T7) / `ImageProbe` | Signatures match. No gap. |
| T8↔T10 | `Kind::WebP` dispatch / webp encoder | T10 extends T8's `ImageProbe`. No gap. |
| T9↔T12 | PNG ladder / `run()` dispatch | T12's dispatch prose does not name `png::ladder`. Ruled: T12 must call it for `Kind::Png`. Carry into T12 dispatch. |
| T11↔T12 | `NameAllocator`, `write_atomic` / `run()` | Specified. No gap. |
| T12↔T20 | `run()` / `compress_pdf` dispatch | Specified. No gap. |
| T12↔T22 | `JobOptions`, `run()` / merge path | Plan originally dispatched `Action::MergePdf` through `run()`, which has no action field. Fixed: separate `run_merge`; `JobOptions` unchanged. |
| T13↔T22 | CLI subcommands / `merge` subcommand | Plan had no CLI route to merge. Fixed: T22 adds `bic merge` and modifies `bic-cli/src/main.rs`. |
| T15↔T3 | PDF `pages`/`encrypted`/`signed` / `Probe` fields | T3 leaves them empty, T15 fills them. No gap. |
| T15↔T16..T20 | `PdfAnalysis` / tier functions | Signatures consistent. No gap. |
| T19↔T15 | Form recursion / `analyse` | Both modified in T19. No gap. |
| T21↔T1 | `gs_available` / dependency list | Plan used `which`, absent from deps. Fixed: std `env::split_paths`. |
| T21↔T20 | `tier2` / tier selection | Available-check specified. No gap. |

Self-consistency rows (one per task):

| Task | Check |
|---|---|
| T1 | Files created match Step 6 `git add`; stub paths match File Structure. Clean. |
| T2 | Tests reference exactly the types Produces declares; `check_schema` defined in Step 3. Clean. |
| T3 | Tests use `probe_bytes`, added in Step 1 note; fixture paths match Step 3. Clean after Default fix. |
| T4 | Five tests map to five behaviours; helper predicates named. Clean after is_graphic_like addition. |
| T5 | Budget test corrected; quality tests corrected to model-consistent magnitudes. Clean. |
| T6 | Three tests corrected; `min_achievable` assertion is self-referential and exact. Clean. |
| T7 | Three tests; fixture list matches Step 3. Clean. |
| T8 | Four tests; `take_encoded` cache contract matches `ImageProbe` Step 3. Clean. |
| T9 | Five tests; duplicate predicate removed. Clean. |
| T10 | One test; method 4 vs 6 distinction stated. Clean. |
| T11 | Four tests; `NameAllocator` batch semantics match Review Focus item 4. Clean. |
| T12 | Three tests; `run()` sequential-by-design with a comment; PNG dispatch added by ruling. Clean. |
| T13 | Parser test + two process tests; `--allow-lower-quality=false` removed (clap bool syntax). Clean. |
| T14 | Manifest schema declared; hand-written by design. Clean. |
| T15 | Three tests; PDF fields wired into T3's `Probe`. Clean. |
| T16 | One test asserts text invariance, not just shrink. Clean. |
| T17 | Two tests; `/DecodeParms` deletion called out. Clean. |
| T18 | Three tests; predictor/smask/indexed each covered. Clean. |
| T19 | One test targets the exact intersection named in Review Focus item 3. Clean. |
| T20 | Three tests; tier-0-only case included. Clean. |
| T21 | Two tests vacuous when gs absent — acceptable; purity re-check added as Step 5. Clean. |
| T22 | Two tests; CLI wiring added by ruling. Clean. |

## Rulings made before execution

1. **Ruling:** corrected the synthetic search model's budgets in T5/T6 (e.g. 30 MB → 3 GB,
   50 MB → 800 MB) and `budget(100_000)` 98_000 → 97_952 — the plan's constants were ~100×
   too small for `size = k·w·h·s²·q^1.5`, so every search test would fail against a correct
   implementation. *Cost if wrong:* implementers would debug phantom algorithm failures.
2. **Ruling:** `is_graphic_like` lives once in `policy.rs` (T4); T9 imports it. *Cost if wrong:*
   duplicate predicate drifts and PNG gating diverges from policy classification.
3. **Ruling:** T3's fixtures are checked-in binaries, not a nonexistent `cargo run --example`.
   *Cost if wrong:* implementer wastes a round creating an example binary.
4. **Ruling:** T21 uses std `env::split_paths` instead of the undeclared `which` crate.
   *Cost if wrong:* undeclared dependency or an extra crate added contrary to the plan.
5. **Ruling:** T22 adds `run_merge` and a `bic merge` subcommand rather than a `JobOptions.action`
   field — adding a field would break every `JobOptions` literal in T12/T13. *Cost if wrong:*
   compile failures across earlier tasks, or merge unreachable from the CLI.
6. **Ruling:** T13 drops `--allow-lower-quality=false`; absence of the flag is the default.
   *Cost if wrong:* clap boolean parsing rejects the `=false` form.
7. **Ruling:** T12 explicitly calls `png::ladder` for `Kind::Png`. *Cost if wrong:* PNG inputs
   fall through to the JPEG path, converting format in violation of D3.
8. **Ruling (environment):** GNU host target + explicit cargo PATH prefix in every shell command,
   because the machine has no MSVC linker. *Cost if wrong:* every implementer's cargo command
   fails with "command not found".
9. **Ruling (Task 1 concern):** `rust-toolchain.toml` stays platform-neutral
   (`channel = "stable"`); the Windows GNU host is selected locally via `RUSTUP_TOOLCHAIN`.
   The implementer's host-qualified channel would break the Arch CI and the Linux checkout.
   Verified: `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` selects the GNU host even with
   `channel = "stable"` in the file. *Cost if wrong:* Linux builds fail with "toolchain not
   installed", and the repo silently becomes Windows-only.
10. **Ruling (Task 1 concern):** `Cargo.lock` is committed. Binary workspace + Arch
    `--frozen --offline` builds require a versioned lockfile. *Cost if wrong:* non-reproducible
    builds and a PKGBUILD that cannot build offline.
11. **Ruling (Task 2 concern):** `Class` gets `#[serde(rename_all = "snake_case")]`. The plan
    says all enums serialize snake_case and the spec's `JobReport` example shows
    `"policy": "document"`; PascalCase would break every report consumer. Covered by a new
    assertion in `roundtrip.rs`. *Cost if wrong:* the Linux shim and CI see a different wire
    format than the frozen contract specifies.
12. **Ruling (Task 2 review minor):** `FileReport.input`/`output` as `String` are JSON display
    strings at the serialization boundary, not live paths; live paths stay `PathBuf` in
    `Request` and `exec`. The brief mandates `String` here. *Cost if wrong:* a later task that
    opens these strings as filesystem paths must use the original `PathBuf` instead.
13. **Ruling (Task 3 pre-dispatch):** Task 3 requires `exif::Reader` but `exif` is absent from
    the plan's dependency list. Add an EXIF dependency and commit the regenerated lockfile.
    *Correction from implementer:* `exif = "0.3"` does not exist on crates.io; the correct crate
    is `kamadak-exif 0.6`, whose library name is `exif`, so the manifest uses
    `exif = { package = "kamadak-exif", version = "0.6" }` while the code keeps `exif::Reader`.
    *Cost if wrong:* Task 3 cannot compile.
14. **Ruling (Task 3 concern):** the plan's `include_bytes!("../../tests/fixtures/...")` paths
    in Task 3 are off by one because `probe.rs` is only one directory below the crate root;
    the implementer corrected them to `../tests/fixtures/...`. All other occurrences in the
    plan live in `src/image/*.rs` (two levels down) are correct — no plan-wide edit needed.
    *Cost if wrong:* compile error, no fixture found.
15. **Ruling (Task 4 concern):** the colour-count gate must sample **256×256** nearest-neighbour
    pixels, not 64×64 (4,096 pixels makes a 50k threshold vacuous, collapsing classification to
    saturation alone and misclassifying low-saturation photos). Plan and Task 9 brief corrected
    in docs commit `6f63513`; Task 4 implementer is applying the code fix and a regression test.
    *Cost if wrong:* wrong compression policy for grayscale/sepia photos, oversized outputs.
    Note: `6f63513` is a controller docs commit made while Task 4 was in flight; the Task 4
    review package will include it and the reviewer must be told to ignore it. Future docs
    edits are only to be committed between tasks.
16. **Ruling (Task 5 concern):** `SearchError::Probe(anyhow::Error)` is approved. The brief's
    single-variant enum could not propagate `SizeProbe::size` errors; later tasks use
    `matches!(.., Infeasible)`, which still works with an extra variant. *Cost if wrong:*
    swallowed probe errors or a compile failure from `?`.
17. **Ruling (Task 5 concern):** `converge` takes the **raw target** and applies `budget()`
    internally — this is what the controller-corrected test constants assume. The parameter is
    renamed `target` with an explicit doc comment warning callers not to pre-subtract, plus a
    focused test. *Cost if wrong:* Tasks 6 and 12 double-apply headroom and leave quality on
    the table.
18. **Ruling (Task 7 concern):** `Decoded::icc` is `None` in M0 — the plan specifies no ICC
    extraction and a zlib dependency is out of scope. Spec §10's "preserve ICC unless sRGB"
    behaviour is deferred and must be surfaced to the human partner at handoff. *Cost if wrong:*
    wide-gamut inputs may shift colour; the compression target is unaffected.
19. **Ruling (Task 8, wasm purity):** `mozjpeg` (and later `webp`) are native C crates. Code-level
    `#[cfg(not(target_arch = "wasm32"))]` is insufficient because Cargo still builds declared
    dependencies for the target. They must be declared under
    `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` with wasm stubs returning an error,
    so `cargo check --target wasm32-unknown-unknown -p bic-core` still exits 0. *Cost if wrong:*
    the purity gate fails and core stops being platform-independent.
20. **Ruling (Task 8 concern):** `ImageProbe` gains `with_subsampling(Subsampling) -> Self`,
    defaulting to Y420, so Task 12 can honour Document=Y444. The `rgba.png` fixture is fully
    transparent so lossy JPEG bleed cannot defeat the exact-white assertion; Task 7's tests must
    still pass. *Cost if wrong:* Document images get chroma-subsampled text edges, or the JPEG
    alpha test is flaky.
21. **Ruling (Task 8 review finding, plan-mandated):** the brief's CMYK assertion
    (`abs_diff < 12` on a neutral patch) passes trivially. Controller overrides the plan: assert
    the known-correct luminance too. Independently verified with Pillow — `cmyk.jpg` is mode
    `CMYK`, 64×64, mean RGB exactly (191,191,191); `photo.jpg` is RGB 384×384, mean
    (169.9,163.9,128.4), so it is colourful enough for the Y420/Y444 and monotonicity tests.
    *Cost if wrong:* a broken CMYK→RGB conversion ships undetected.
22. **Ruling (Task 10 concern):** `encode_advanced` is approved so method 4/6 is genuinely
    honoured. Final WebP bytes at method 6 must be no longer than the cached method-4 bytes for
    the accepted `(q, scale)` — `take_encoded` returns the shorter (and falls back to method 4 on
    error). *Cost if wrong:* the search certifies a budget-compliant size, then a larger final
    encode silently produces an over-budget file reported as `reached: true`.
23. **Ruling (Task 11 concern):** the plan's test typo claimed the third batch output was
    `/b/report-compressed-3.pdf`; per-batch semantics make it `/c/report-compressed-3.pdf`.
    The implementer used the correct path. *Cost if wrong:* a wrong-path assertion would have
    forced incorrect allocator behaviour.
24. **Ruling (plan sequencing, affects T12/T14):** Task 14's corpus manifest includes PDF cases
    with `expect_reached = true`, but the PDF engine does not land until Tasks 15–20. Task 14 will
    ship image-only cases; PDF cases are added in Task 20. Task 12's `run()` treats `Kind::Pdf`
    as a clear "not yet implemented" failure to be replaced in Task 20. *Cost if wrong:* the
    corpus test fails for six tasks straight and gets "fixed" by weakening its assertions.
25. **Ruling (Task 12 blocker, dependency cycle):** the plan put `JobReport`/`FileReport`/
    `Status`/`Warning`/`Params`/`SCHEMA` in `bic-ipc` while `bic-ipc` already depends on
    `bic-core`; returning them from `bic_core::exec::run` would create a cycle. Move them into
    `crates/bic-core/src/report.rs` (the spec's own file tree already lists that file) and have
    `bic-ipc` re-export them so `bic_ipc::JobReport` etc. stay source-compatible. `Request`,
    `Action`, `PolicyChoice`, `Origin`, `SchemaError` stay in `bic-ipc`. *Cost if wrong:* either an
    unbuildable workspace or a broken frozen report contract.
26. **Ruling (Task 12 blocker, PNG floor):** the PNG ladder adapter may not select the 0.4 rung
    for Document (below `s_floor = 0.50`). Add a rung at exactly the class's `s_floor` (0.50
    Document, 0.30 Photo) and select the largest rung with `scale <= requested` AND
    `scale >= s_floor`. *Cost if wrong:* the search certifies one scale floor and the encoder
    silently goes below it.
27. **Ruling (Task 12 review finding):** with `allow_lower=true`, PNG's `s_lo` was 0.15 but the
    ladder's smallest rung is 0.4/0.3, so converge step 0 always errored. Keep ruling 26: PNG's
    `SearchCfg.s_lo` stays at the **class** floor (0.50/0.30) regardless of `allow_lower`, while
    the lowered quality floor still applies. *Cost if wrong:* a supported option fails every PNG
    input, or the resolution floor is silently breached.
28. **Ruling (Task 14 debug finding):** the mozjpeg "Missing Huffman code table entry" failure
    on high-entropy photos is a real engine defect and must be fixed, not worked around by fixture
    choice. Root cause found by systematic investigation: mozjpeg's `JCP_MAX_COMPRESSION` profile
    combines progressive scans with trellis quantization, so later passes emit DCT symbols absent
    from earlier-pass Huffman histograms. Fix in `6a13388` forces a single sequential scan.
    Controller independently verified: 59 workspace tests pass, wasm exit 0. *Cost if wrong:*
    ordinary noisy photographs fail to compress with exit 3.
29. **Ruling (Task 17 blocker):** the brief's width assertion at `target_dpi=150` is impossible
    because the scanned fixture is 100 dpi and `scale = (target/effective).min(1.0)` must never
    upscale. Keep the formula; change that test to `72.0` and add a separate no-upscale test at
    150. *Cost if wrong:* either the formula is broken to satisfy a bad test, or fixtures used by
    Tasks 15–16 get churned needlessly.
30. **Ruling (Task 18 review, severity promotion):** three reviewer-labeled Minor items are
    promoted to IMPORTANT: (a) unbounded zlib inflate, (b) unchecked `/Columns` arithmetic,
    (c) SMask/base dimension mismatch when re-encode grows. Untrusted PDFs are the product's core
    threat model, so zip bombs and allocation overflows are not polish. Joined with the
    reviewer's `/Decode` silent-corruption finding in one fix round. *Cost if wrong:* visually
    wrong PDFs, OOM, or a panic on hostile input.
    Resolved ⚠️: multi-filter stacks are comma-joined by `analyse` and safely skipped by tier1's
    exact-match dispatch — no abort.
31. **Ruling (Task 19 review):** four findings enter fix round 1 — CRITICAL inline-image placement
    (`cm` must be identity: PDF inline images paint into the unit square), plus unsupported `/DP`,
    inherited-resource shadowing, and double-splicing of shared content streams. All can silently
    corrupt documents. *Cost if wrong:* every inline image renders ~20,000× too large, or a
    rewritten page loses its inherited fonts.
32. **Ruling (Task 20 context correction):** the dispatch wrongly claimed PDF fixtures existed
    under `crates/bic-cli/tests/corpus/`; `corpus()` in `corpus.rs:12-16` resolves to root
    `corpus/`. Copy the four existing PDF fixtures there, author `form.pdf` (real one-page
    AcroForm) and `corrupt.pdf` (truncated), and commit. Encrypted/corrupt cases have
    `reached=false` because they are hard failures. Tier 2 is unavailable until Task 21.
    *Cost if wrong:* corpus cases cannot find their inputs, or a stub fixture makes the golden
    assertions meaningless.
33. **Ruling (Task 21 review):** gs output validated by lopdf parse + page-count match before
    acceptance; a silent malformed output would otherwise reach the user's file. Test via a pure
    helper so it runs without Ghostscript installed. *Cost if wrong:* corrupt PDFs shipped as
    successful compressions.
34. **Ruling (Task 22 blocker):** the brief's "impossible" merge test (4 images, 50 KB) is
    actually feasible because the mandated `policy_lower` retry is the escape hatch. Change its
    target to 8,000 B (below the 2 KiB headroom floor per image) and add a 10,000 B test that
    asserts `Ok` with lower-policy params, so the retry branch is genuinely covered.
    *Cost if wrong:* either the retry is removed from the algorithm to satisfy a bad test, or
    the retry branch ships with no test.
35. **Ruling (final review, release panic strategy):** change `[profile.release] panic` from
    `"abort"` (locked by the plan) to `"unwind"` so the existing `catch_unwind` around libjpeg
    actually contains encoder panics. Spec §8.2's "one bad file never fails the batch" is the
    binding authority for unattended presets. *Cost if wrong:* slightly larger release binary and
    marginal startup cost, which may matter for M1's 150 ms budget — measure then.

## Dispatch log

- Task 1: dispatched, BASE `5b3048a`, agent `ses_df3e70368ffetrjh0neDy0bsq4`.
- Task 1: pre-review concern fixes applied (rulings 9 and 10), commits `5ac4e9e`..`64de550`.
- Task 1: task reviewer dispatched, agent `ses_df3e2b65dffeKhGTuOmszXnmh3`, diff `5b3048a..64de550`.
- Task 2: dispatched, BASE `64de550`, agent `ses_df3e1af78ffeG3U2P4U6r2nTJm`.
- Task 2: pre-review concern fix (ruling 11), commits `20c05c4`..`32bb9fd`.
- Task 2: task reviewer dispatched, agent `ses_df3dd66caffepY2lZQScZU2cos`, diff `64de550..32bb9fd`.
- Task 3: dispatched, BASE `32bb9fd`, agent `ses_df3dbcca1ffe88pYuXRhbQGQIb`.
- Task 3: task reviewer dispatched, agent `ses_df3d3d9e1ffeEpbIHuA94hoR44`, diff `32bb9fd..0f00d61`.
- Task 4: dispatched, BASE `0f00d61`, agent `ses_df3d1e80bffe59MPf46yrIMeYo`.
- Task 4: pre-review concern fix (ruling 15), commits `c5b4bcc`..`cbb6fd4`.
- Task 4: task reviewer dispatched, agent `ses_df3cc9ad9ffeNYw1nqGaLAz53V`, diff `0f00d61..cbb6fd4`.
- Task 5: dispatched, BASE `cbb6fd4`, agent `ses_df3ca94adffelMR1C6TAfhdegz`.
- Task 5: pre-review concern fix (rulings 16 and 17), commits `50f8974`..`5432dcd`.
- Task 5: task reviewer dispatched, agent `ses_df3c3e4c0ffeVW6Sn0be8PPeml`, diff `cbb6fd4..5432dcd`.
- Task 5: fix round 1/5 — IMPORTANT: lower-mid bisection stalls at `q_max-1`; resume implementer.
- Task 5: fix round 1/5 complete, commit `842dfb2`; scoped re-review dispatched,
  agent `ses_df3c048d0ffe1dkaMX1G4uY14x`, fix diff `5432dcd..842dfb2`. Re-review clean.
- Task 6: dispatched, BASE `842dfb2`, agent `ses_df3bf1f64ffelRmfNPzmzOBJXY`.
- Task 6: task reviewer dispatched, agent `ses_df3bb9ec3ffe2rCbRQsvnxl62Z`, diff `842dfb2..f52efd6`.
- Task 7: dispatched, BASE `f52efd6`, agent `ses_df3b9c29fffeMcZSCssED3em2Q`.
- Task 7: task reviewer dispatched, agent `ses_df3b581eaffeHMcXUKiXnTU6wC`, diff `f52efd6..0f6edb7`.
- Task 8: dispatched, BASE `0f6edb7`, agent `ses_df3b382d8ffelil1jQ27xSKer0`.
  Follow-up sent: target-scope native C deps in Cargo.toml, not just cfg-gated code.
- Task 8: pre-review concern fix (ruling 20), commits `ea0858d`..`c34bbf8`.
- Task 8: task reviewer dispatched, agent `ses_df3a827cbffe6DlE3xOPa9Yvge`, diff `0f6edb7..c34bbf8`.
- Task 8: fix round 1/5 — IMPORTANT: CMYK assertion passes trivially; resume implementer.
- Task 8: fix round 1/5 complete, commit `e237aa6`; scoped re-review dispatched,
  agent `ses_df3a3bd57ffeNFYHp3q0GgsvVc`, fix diff `c34bbf8..e237aa6`. Re-review clean.
- Task 9: dispatched, BASE `e237aa6`, agent `ses_df3a29aefffeBuZXA6OXaG6pxH`.
- Task 9: task reviewer dispatched, agent `ses_df3981590ffeBngfA2bRtXdQyV`, diff `e237aa6..d20cc87`.
- Task 10: dispatched, BASE `d20cc87`, agent `ses_df395c72fffeYL355s6iXvfLx1`.
  Follow-up: final method-6 bytes must not exceed the probed method-4 bytes (ruling 22).
- Task 10: pre-review concern fix (ruling 22), commits `b3428d7`..`a3d81d4`.
- Task 10: task reviewer dispatched, agent `ses_df38df8c7ffe0c8IyQ3fWjh5uo`, diff `d20cc87..a3d81d4`.
- Task 11: dispatched, BASE `a3d81d4`, agent `ses_df38c4f5effe74ibkhHFAdKBuW`.
- Task 11: task reviewer dispatched, agent `ses_df387b251ffeFrs0wMcyCmIG9U`, diff `a3d81d4..e289db5`.
- Task 12: dispatched, BASE `e289db5`, agent `ses_df384e440ffeU36D4WbsvwMarI`.
  NEEDS_CONTEXT resolved: ruling 25 (dependency cycle → report types move to bic-core),
  ruling 26 (PNG adapter must respect s_floor).
- Task 12: task reviewer dispatched, agent `ses_df3776aeeffemh3z659V4ni6fK`, diff `e289db5..a4122dd`.
- Task 12: fix round 1/5 — IMPORTANT: `allow_lower=true` breaks all PNGs; resume implementer.
- Task 12: fix round 1/5 complete, commit `ee16d76`; scoped re-review dispatched,
  agent `ses_df36faae1fferGcaVZcbVnPOkH`, fix diff `a4122dd..ee16d76`. Controller re-confirmed
  wasm gate exit 0 with the target-scoped `time` dep. Re-review clean.
- Task 13: dispatched, BASE `ee16d76`, agent `ses_df36dcdc2ffeTcBmFec8WTsi8D`.
  Approved fixture correction: screenshot.png replaces photo.jpg for the exit-4 test.
- Task 13: task reviewer dispatched, agent `ses_df3672542ffe6qsbVUMN2WsJYp`, diff `ee16d76..68b7b66`.
- Task 14: dispatched, BASE `68b7b66`, agent `ses_df36486afffe1vY5VlqMzARTIH`.
  Ruling 24 carried: image-only corpus; PDF cases added in Task 20.
- Task 14: correctness concern — mozjpeg "Missing Huffman code table entry" on high-entropy
  12 MP JPEG. Debug subagent dispatched (systematic-debugging), agent `ses_df35083caffeshzi48ycuO3KY1`.
  Root cause found and fixed in `6a13388`; controller verified 59 tests + wasm. Report:
  `.superpowers/sdd/2026-11-23-m0-engine-and-cli/debug-mozjpeg-report.md`.
- Task 14: task reviewer dispatched, agent `ses_df332dce8ffeGyruAF2KfmnjO2`, diff `68b7b66..487cc25f`
  (Task 14's own commit only; the later debug fix excluded from this review).
- Task 15: dispatched, BASE `6a13388`, agent `ses_df3301050ffeeHfdphzL2eAUit`.
- Task 15: task reviewer dispatched, agent `ses_df31e16b2ffeneUn4eGihV3IKu`, diff `6a13388..24d5f41`.
- Task 16: dispatched, BASE `24d5f41`, agent `ses_df31b03e9ffeSNKT4Mgew43JF4`.
- Task 16: task reviewer dispatched, agent `ses_df3146c3cffev5L8JEtM48175L`, diff `24d5f41..5a5b922`.
  Note: object-stream emission deferred to Task 20's final save (lopdf API constraint).
- Task 17: dispatched, BASE `5a5b922`, agent `ses_df3115f4affeIhQSGdqR7PHm2M`.
  NEEDS_CONTEXT resolved: ruling 29 (downscale test at 72 dpi + no-upscale test at 150).
- Task 17: task reviewer dispatched, agent `ses_df3042629ffeEIU1UwqO784tdE`, diff `5a5b922..c6eac3a`.
- Task 18: dispatched, BASE `c6eac3a`, agent `ses_df3017e83ffe1oBz25cOBmkzy6`.
  Carried forward: SMask must be re-encoded as DeviceGray Flate, not flattened onto white.
- Task 18: task reviewer dispatched, agent `ses_df2e9f352ffewZ46QCi95iUY3e`, diff `c6eac3a..a754dcb`.
- Task 18: fix round 1/5 — IMPORTANT: `/Decode` corruption + three promoted robustness items
  (zip bomb, unchecked arithmetic, SMask dimension mismatch); resume implementer.
- Task 18: fix round 1/5 complete, commit `d191143`; scoped re-review dispatched,
  agent `ses_df2d7bcccffeTrfePkQcGfWivQ`, fix diff `a754dcb..d191143`. Re-review clean.
- Task 19: dispatched, BASE `d191143`, agent `ses_df2d3912effe4YwAIf2sNcaeFp`.
- Task 19: task reviewer dispatched, agent `ses_df2ba755bffevr8WdfzzhyJ2FV`, diff `d191143..ee8715e`.
- Task 19: fix round 1/5 — CRITICAL unit-square placement + 3 IMPORTANT resource/decode issues;
  resume implementer.
- Task 19: fix round 1/5 complete, commit `0bc560f`; scoped re-review dispatched,
  agent `ses_df2a41a3bffeGThIACT1xwztMT`, fix diff `ee8715e..0bc560f`. Re-review clean.
- Task 20: dispatched, BASE `0bc560f`, agent `ses_df2a18ffaffewYEYpMSBrKqmy9`.
  Carried forward: corpus PDF cases, real lopdf page count, object streams at final save, text
  invariance, signed-PDF warning, no rasterization.
  NEEDS_CONTEXT resolved: ruling 32 (root corpus/ fixtures, author form/corrupt, tier 2 deferred).
- Task 20: task reviewer dispatched, agent `ses_df288eff9ffe8KdTJr8j73VIlz`, diff `0bc560f..fae12d3`.
- Task 21: dispatched, BASE `fae12d3`, agent `ses_df28542d3ffeVq5cdXZxDbAjIU`.
- Task 21: task reviewer dispatched, agent `ses_df278252fffeVseaGhsZwlEZ8R`, diff `fae12d3..824eb46`.
- Task 21: fix round 1/5 — IMPORTANT: unvalidated Ghostscript output; resume implementer.
- Task 21: fix round 1/5 complete, commit `81e90e7`; scoped re-review dispatched,
  agent `ses_df26b2cefffeGnCqEmjjSmI6mE`, fix diff `824eb46..81e90e7`. Re-review clean.
- Task 22: dispatched, BASE `81e90e7`, agent `ses_df268ef8cffe9gdoA2ggarxGoT`.
  NEEDS_CONTEXT resolved: ruling 34 (8 KB infeasible test + 10 KB lower-retry test).
- Task 22: task reviewer dispatched, agent `ses_df2529384ffeiv2QV1dmAx1gh1`, diff `81e90e7..ca34719`.
- Task 22: complete, all task reviews clean.
- Final whole-branch review dispatched, agent `ses_df24ea807ffeg9gN15AYS2PzG8`,
  diff `25d0a37..ca34719` (37 commits, 73 files). Verdict: WITH FIXES — 2 Critical, 3 Important.
- Final fix wave dispatched (single agent, all findings), agent `ses_df247fb1cffeHdN7LmsF9lEIix`.
  Controller ruling: release profile `panic = "unwind"` (deviation from plan, justified by
  spec §8.2 batch isolation). *Cost if wrong:* slightly larger/slower release binary.
- Final fix wave complete, commit `00c3423` (11 files, +574). Scoped re-review dispatched,
  agent `ses_df22b92aaffe18JUTqO3mQs2QD`, fix diff `ca34719..00c3423`. This is the last gate.
- Final re-review verdict: 5 of 6 findings ADDRESSED; one residual adjudicated below.
- Parked findings:
  - Final-wave residual: `image/jpeg.rs:134-145` `panic_unwind_containment_is_active` is claimed
    as release-profile evidence but Cargo forces unwind for test targets, so it cannot distinguish
    `panic="abort"` from `panic="unwind"`. **Ruling:** the substantive fix is correct and verified
    directly — `Cargo.toml:42` is `panic = "unwind"` with no `.cargo/config` override. The test is
    misleading documentation, not a runtime defect, so no second fix wave. Rename or replace it
    with a profile-inspection check during M1 release profiling. *Cost if wrong:* a future reader
    may trust a tautological test; runtime batch isolation is unaffected.

## Task 22 review resolution

- ⚠️ CMYK fidelity: already pinned by Task 8's strengthened CMYK tests (luminance 191 band plus
  non-neutral cyan fixture on the shared decode path). Resolved.

## Task 21 review resolution

- ⚠️ runtime subprocess behaviour: Ghostscript absent; documented as inspection-only, with
  host-independent validation tests covering the corruption risk. Accepted.
- Fix round 1 re-review clean: both findings ADDRESSED; validation helper is on the real path.

## Task 20 review resolution

- ⚠️ fixture genuineness: controller opened both with pypdf — `form.pdf` is 709 B, 1 page,
  `/AcroForm` present with 1 field; `corrupt.pdf` is 61 B truncated `%PDF-1.7` garbage. Resolved.
- ⚠️ hand-checked size ceilings: accepted on report rationale; corpus is explicitly hand-written.
- Debug-build PDF probes ~2 min for the full suite: tier1 recompression + level-6 serialization,
  no per-probe re-parse. Acceptable for M0; revisit in release profiling.

## Task 19 review resolution

- Fix round 1 re-review clean: all four findings ADDRESSED. Reviewer verified the critical
  identity-`cm` fix with a before/after CTM test and the dedupe with a shared-content-stream test.

## Task 18 review resolution

- ⚠️ multi-filter stacks: resolved by controller — `analyse` comma-joins, tier1 exact-match skips.
- Fix round 1 re-review clean: all four findings ADDRESSED. Controller note: 64 MiB inflate cap
  is an explicit error for oversized images; accepted safety tradeoff.

## Task 17 review resolution

- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved.
- ⚠️ text/vectors/fonts byte-for-byte invariance after save/reload untested; Task 20's golden PDF
  cases must pin it. Carry into Task 20 dispatch.
- ⚠️ SMask: DCTDecode base image currently flattens alpha onto white while `/SMask` remains in the
  dict — Task 18 owns the fix. Carry into Task 18 dispatch explicitly.

## Task 16 review resolution

- ⚠️ "content streams byte-identical": `doc.compress()` changes encoded bytes but preserves
  decoded content; plan Step 3 explicitly mandates `compress()`, so the governing contract is
  decoded-text/page invariance, which is asserted. Resolved.
- Reviewer verified lopdf v0.37 source: `prune_objects` retains reachable page/annotation objects
  and `Dictionary::remove` cannot panic. No data-loss risk.

## Task 15 review resolution

- ⚠️ wasm gate: reviewer ran it directly — passes with lopdf `wasm_js`. Resolved.
- ⚠️ fixture genuineness: reviewer inspected bytes directly — scanned.pdf 12 pages/12 DCT
  images, thesis.pdf 2 pages with Tj + 1 image, signed.pdf has /Sig, encrypted.pdf has /Encrypt.
  Resolved.

## Task 14 review resolution

- ⚠️ exact byte ceilings: report supplies hand-check rationales for all non-obvious cases;
  accepted. ⚠️ long-path fixture: Windows checkout needs `core.longpaths true` plus OS
  `LongPathsEnabled`; document in CI setup, not an implementation defect.

## Task 13 review resolution

- ⚠️ dash-prefixed path: controller ran `bic compress --target 40k --json -- -foo.jpg` from a
  temp dir — exit 0, valid JSON, `-foo-compressed.jpg` produced. Resolved.

## Task 11 review resolution

- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved.

## Task 10 review resolution

- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved.
- ⚠️ `take_encoded` receiving the search's accepted `(q, scale)`: carry as an explicit check in
  the Task 12 dispatch, where `exec` wires `converge` to `take_encoded`.

## Task 9 review resolution

- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved. Wasm stub is honest (returns full PNG,
  skips only oxipng recompression).

## Task 7 review resolution

- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved.
- Reviewer independently verified all 8 EXIF orientations (including transpose/transverse
  compositions) and the genuine binary fixtures with read-only Pillow inspection.

## Task 6 review resolution

- ⚠️ cfg constants outside hunk context: resolved from prior-task review facts (q_lo 60, q_max 88,
  s_lo 0.30, headroom 2%/2 KiB) plus the numeric assertions in the new tests. Resolved.

## Task 4 review resolution

- ⚠️ Task 9 must import `is_graphic_like` from `policy.rs` — carried explicitly into the Task 9
  dispatch; it is `pub` and crate-root re-exported.
- ⚠️ test/wasm results: controller re-confirmed wasm gate exit 0. Resolved.
- Ruling carried forward: Task 9's colour gate uses the corrected 256×256 sample (brief regenerated).

## Task 3 review resolution

- ⚠️ binary fixtures: controller verified with Pillow — `anim.webp` has 2 frames, `tiny.png`
  is 4×4. Resolved.
- ⚠️ wasm gate: controller re-confirmed exit 0. Resolved.

## Task 1 review resolution

- ⚠️ wasm gate: controller re-confirmed `cargo check -p bic-core --target wasm32-unknown-unknown`
  exits 0 with both env vars set. Resolved.
- ⚠️ dependency majors: no version was specified by the plan; each consuming task (T8/T9/T10/T15)
  compiles against the chosen majors, which is the verification. Noted as a standing check.
- ⚠️ Cargo.lock regrowth: **standing instruction** — every task that adds a dependency must
  commit the regenerated `Cargo.lock` in that task's commit. Carry into all dispatches.

## Progress

- [x] Task 1: complete (commits `5b3048a`..`64de550`, review clean)
- [x] Task 2: complete (commits `64de550`..`32bb9fd`, review clean)
- [x] Task 3: complete (commit `0f00d61`, review clean)
- [x] Task 4: complete (commits `0f00d61`..`cbb6fd4`, review clean)
- [x] Task 5: complete (commits `cbb6fd4`..`842dfb2`, 1 fix round, re-review clean)
- [x] Task 6: complete (commit `f52efd6`, review clean)
- [x] Task 7: complete (commit `0f6edb7`, review clean)
- [x] Task 8: complete (commits `0f6edb7`..`e237aa6`, 1 fix round, re-review clean)
- [x] Task 9: complete (commit `d20cc87`, review clean)
- [x] Task 10: complete (commits `d20cc87`..`a3d81d4`, review clean)
- [x] Task 11: complete (commit `e289db5`, review clean)
- [x] Task 12: complete (commits `e289db5`..`ee16d76`, 1 fix round, re-review clean)
- [x] Task 13: complete (commit `68b7b66`, review clean)
- [x] Task 14: complete (commit `487cc25f`, review clean; plus verified debug fix `6a13388`)
- [x] Task 15: complete (commit `24d5f41`, review clean)
- [x] Task 16: complete (commit `5a5b922`, review clean)
- [x] Task 17: complete (commit `c6eac3a`, review clean)
- [x] Task 18: complete (commits `a754dcb`..`d191143`, 1 fix round, re-review clean)
- [x] Task 19: complete (commits `ee8715e`..`0bc560f`, 1 fix round, re-review clean)
- [x] Task 20: complete (commit `fae12d3`, review clean)
- [x] Task 21: complete (commits `824eb46`..`81e90e7`, 1 fix round, re-review clean)
- [x] Task 22: complete (commit `ca34719`, review clean)

All 22 plan tasks complete. Final whole-branch review next.

Deferred minors:
- Task 1: 17 "unused workspace dependency" warnings from declaring all deps before any crate
  consumes them. Plan-mandated; clears as Tasks 2+ opt in. Final review should not treat a
  warning-free build as a regression signal.
- Task 3: animation detection uses a raw 4-byte substring scan (probe.rs:69-71, 82-84) — a
  static WebP/PNG whose compressed payload happens to contain `ANIM`/`acTL` is a silent false
  positive. Chunk-header parsing at RIFF offset 12 / PNG offset 8 is the fix.
- Task 3: EXIF `Make` uses strict `from_utf8` (probe.rs:92-95), dropping non-UTF-8 camera
  strings; `from_utf8_lossy` + trailing-space trim would be safer.
- Task 3: no static-WebP negative animation test, and `byte_len`, `probe(&Path)`, `exif_make`,
  WebP dimensions are untested in-tree.
- Task 3: `image = "0.25"` default features pull ~90 transitive crates; consider
  `default-features = false, features = ["jpeg","png","webp"]` for build weight.
- Tasks 1–3: `cargo fmt --all -- --check` fails on committed files (rustfmt was absent when
  they were written; installed since). All future dispatches must run it before committing;
  final review should triage a single formatting fix wave.
- Task 4: controller-mandated regression test asserts `is_graphic_like` directly rather than
  `classify`; delegation makes the guarantee hold, but a Probe-based assertion would be clearer.
- Task 4: `sx * w` / `sy * h` computed in `usize` overflows only for unrealistic h > ~16.8M
  (>50 MB buffer) on 32-bit wasm; promote to u64 only if tall-input robustness is wanted.
- Task 6: step 5's verification branch re-probes after mutating q/scale but does not re-assert
  `bytes <= budget`; unreachable with monotone encoders, so the returned outcome always fits.
- Task 6: step 3 nudges and step 4 headroom recovery have no isolating test (`q_max=88` binds in
  the mandated test); a non-binding-q_max case would cover them.
- Task 6: only 1 of 3 new tests failed at RED; the other two describe already-working behaviour.
  Process observation, not a correctness defect.
- Task 7: orientation test asserts only w/h, so values 5/7/8 would also pass; no committed pixel
  content assertions or tests for orientations 2,3,4,5,7,8.
- Task 7: `icc_is_srgb` has no committed unit test (temporary test was deleted).
- Task 7: alpha flatten test covers a=0 only, not the a=128 rounding path.
- Task 8: `resize_rgb` silently returns an unscaled clone if `ImageRef::new`/`resize` errors,
  which would make `size()` report bytes for wrong dimensions. Unreachable for decoder output.
- Task 8: libjpeg `catch_unwind` path still prints to stderr via the default panic hook.
- Task 8: Y444 vs Y420 is verified only by encoded length, not actual SOF sampling factors.
- Task 9: indexed PNG was written with the `png` crate because `image` 0.25 has no palette
  encoder API — justified deviation from the plan's literal prescription.
- Task 9: Lanczos3 on straight RGBA can bleed colour from fully-transparent pixels into edges.
- Task 9: `assert!(b.len() < a.len())` depends on the tuned `screenshot.png` fixture; brittle if
  the fixture is ever edited.
- Task 10: no permanent test proves `take_encoded` delivers method-6 bytes when shorter; a
  future refactor always returning cached method-4 bytes would pass all permanent tests.
- Task 10: doc comment hard-codes "method 4 is libwebp's default" — version-sensitive.
- Task 12: `FileReport` has no free-text failure reason; skipped files emit `FileStarted` without
  `FileFinished`; `Status::Ok` is set unconditionally while `reached` is computed separately;
  PDF's `UnsupportedFormat` warning is attached only after path checks.
- Task 13: error text says "at least 10 KB" while the enforced floor is 10,000 bytes (binary KB
  would be 10,240) — cosmetic wording.
- Task 14: `pdf_page_count` counts raw `/Page` tokens and will also match `/PageMode`,
  `/PageLayout`, `/PageCount`, `/PageLabels`, and misses compressed `/ObjStm` pages. Must be
  replaced or hardened with `lopdf` before Task 20 trusts `expect_pages`.
- Task 14: two `unwrap()`s in the corpus loop lack the case-name context every other assertion has.
- Task 14: per-case exit codes not asserted (0/4 covered elsewhere; 1/2/3 only manual).
- Task 14: the 307-char fixture needs `core.longpaths true` on Windows checkout; document in CI.
- Task 15: malformed image dictionaries with zero Width/Height are still counted as `Some` with
  DPI 0; return None instead. Form XObject text missed by `has_text` (deferred to Task 19).
  `probe()` runs full `analyse()` just for three fields — optimize only if profiling shows cost.
  lopdf default features pull extra wasm deps — revisit only if wasm size becomes a target.
- Task 16: four discarded `Option<Object>` from `Dictionary::remove` emit `unused_must_use`
  warnings; one shrink test's name claims a page-count assert it does not make; page-level
  `/Thumb` stripping untested in the synthetic fixture.
- Task 17: tier1 rewrite is in-place and sequential — a mid-batch error leaves earlier images
  mutated (each write internally consistent, so no invalid PDF). Stage-then-apply or document
  discarding `doc` on error. `target_dpi <= 0` would yield a degenerate scale.
- Task 18: shared SMask rewritten by whichever parent is last; stencil `/Mask` not resized with
  parent; `resize_gray` early-return at scale 1.0 can mismatch dict dims for extreme aspect ratios;
  64 MiB inflate cap rejects larger legitimate images (explicit error).
- Task 19: `EI` immediately followed by a delimiter is rejected; zlib `StreamEnd` over-strict;
  `has_text` can be inaccurate when one inline image in a stream is unsupported.
- Task 20: `max_dpi` folds unfiltered DPIs while `min_dpi` filters — a crafted all-zero-DPI PDF
  can panic in `.clamp()`; filter both or error. `SignatureInvalidated` warning is emitted even
  when compression fails and no output exists. `form.pdf` corpus case does not assert that
  `/AcroForm /Fields` survives the rewrite.
- Task 21: gs output parsed twice (tier2.rs:202 and mod.rs:73) — redundant but harmless. No OS
  sandbox on Windows M0; spawn/timeout/stderr/cleanup paths inspection-only.
- Task 22: `search_cfg` duplicated byte-for-byte in `merge.rs` and `exec.rs`; overflow path
  reports current size as `min_achievable` rather than a true floor; retry test's 16 KB window
  tied to the exact checked-in `photo.jpg` encoder output.
Parked findings: none yet.
