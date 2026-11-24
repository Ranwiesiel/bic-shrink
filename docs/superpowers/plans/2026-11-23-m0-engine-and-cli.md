# M0 — Compression Engine & CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `bic` binary that compresses JPEG/PNG/WebP/PDF files to a byte-exact size target, driven entirely from the command line, with a machine-readable report.

**Architecture:** `bic-core` holds all logic behind two seams — a `SizeProbe` trait that the convergence search drives, and a `Progress` event callback that the runner drives. The search is generic over `SizeProbe` so it is unit-tested against a synthetic size model instead of real encodes. Image and PDF backends are separate modules behind one `plan → run` pipeline. `bic-cli` is a thin argv/exit-code shell over `run()`.

**Tech Stack:** Rust 2021, `image`, `fast_image_resize`, `mozjpeg`, `oxipng`, `imagequant`, `webp`, `lopdf`, `rayon`, `serde`/`serde_json`, `thiserror`, `clap`.

**Spec:** `docs/superpowers/specs/2026-11-23-built-in-compress-design.md`

## Global Constraints

- Release profile: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`. Never `-C target-cpu=native`.
- `bic-core` must compile for `wasm32-unknown-unknown`. This is the purity gate: no subprocess, no OS threading, no `cfg(windows)`/`cfg(unix)`.
- `bic-core` must never call `std::process::Command`. The Ghostscript tier lives behind a `#[cfg(not(target_arch = "wasm32"))]` boundary and is the only exception, isolated in `pdf/tier2.rs`.
- Budget formula, verbatim: `budget = target − max(2 KiB, 2% of target)`.
- Policy floors, verbatim:

  | Class | `q_floor` | `q_max` | `s_floor` | Subsampling |
  |---|---|---|---|---|
  | `Document` | 70 | 92 | 0.50 | 4:4:4 |
  | `Photo` | 60 | 88 | 0.30 | 4:2:0 allowed |
  | lower tier (`--allow-lower-quality`) | 25 | 92 | 0.15 | 4:2:0 allowed |

- Exit codes: `0` all reached · `1` partial · `2` usage · `3` nothing produced (hard failure) · `4` nothing produced (all merely unreachable).
- Output naming: `<stem>-compressed<ext>`, then `-compressed-2`, `-compressed-3`. Never overwrite the input. Write to a temp file in the destination directory, then rename.
- `Request.schema` and `JobReport.schema` are both `1`. Unknown major → exit 2.
- No format conversion: never write PNG as JPEG, never rasterize a PDF. Downscaling is not conversion.
- Every path is `OsString`/`PathBuf` end-to-end. Never `String` for a path.

## Review Focus

These are input classes the spec implies but no single task's happy-path test would catch. Each has a test pinned in the task that owns the code.

1. **An RGBA image whose output format is JPEG** — JPEG has no alpha. A reasonable person expects a correct-looking image on white, not garbage or an error. Spec is silent. Test in Task 8.
2. **A CMYK (4-component) JPEG** — phone scans and print exports produce these. A reasonable person expects correct colours, not a magenta cast. Test in Task 8.
3. **An inline image nested inside a Form XObject** — the spec names both features separately; their intersection is where a naive XObject walk silently misses bytes. Test in Task 19.
4. **Two inputs with the same basename from different directories in one batch** — collision handling is specified per-run, not per-batch. A reasonable person expects both outputs to exist. Test in Task 11.
5. **A target reachable only by violating `s_floor`** — the tool must report `Unreachable` (exit 4), never silently produce a file below the floor that the user believes was "acceptable quality". Test in Task 6 and Task 13.

---

## File Structure

```
Cargo.toml                                  workspace manifest
rust-toolchain.toml                         pinned toolchain + wasm32 target
crates/bic-ipc/src/lib.rs                   Request, JobReport, all contract enums
crates/bic-core/src/lib.rs                  re-exports, module wiring
crates/bic-core/src/policy.rs               Class, Policy, classify(), policy_for()
crates/bic-core/src/probe.rs                Probe, Kind, sniff()
crates/bic-core/src/search.rs               SizeProbe, SearchCfg, converge(), budget()
crates/bic-core/src/output.rs               output path, atomic write, pre-flight
crates/bic-core/src/exec.rs                 CancelToken, Progress, run()
crates/bic-core/src/image/mod.rs            image plan/dispatch
crates/bic-core/src/image/decode.rs         decode, EXIF orient, ICC, alpha policy
crates/bic-core/src/image/resize.rs         fast_image_resize wrapper
crates/bic-core/src/image/probe.rs          ImageProbe: SizeProbe over real encoders
crates/bic-core/src/image/jpeg.rs           mozjpeg encode
crates/bic-core/src/image/png.rs            oxipng + imagequant ladder
crates/bic-core/src/image/webp.rs           libwebp lossy encode
crates/bic-core/src/pdf/mod.rs              pdf plan/dispatch, tier selection
crates/bic-core/src/pdf/analyse.rs          xref walk, XObject inventory, effective DPI
crates/bic-core/src/pdf/tier0.rs            structural cleanup
crates/bic-core/src/pdf/tier1.rs            image XObject recompression
crates/bic-core/src/pdf/tier2.rs            Ghostscript subprocess (optional)
crates/bic-core/src/pdf/merge.rs            images → single PDF
crates/bic-cli/src/main.rs                  argv, target parsing, exit codes
crates/bic-cli/tests/cli.rs                 end-to-end process tests
crates/bic-gui/src/main.rs                  M0 stub: exits 2 with "not implemented"
corpus/                                     fixtures + manifest.toml
```

---

### Task 1: Workspace scaffold and the purity gate

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `.gitignore`
- Create: `crates/bic-core/src/lib.rs`, `crates/bic-core/Cargo.toml`
- Create: `crates/bic-ipc/src/lib.rs`, `crates/bic-ipc/Cargo.toml`
- Create: `crates/bic-cli/src/main.rs`, `crates/bic-cli/Cargo.toml`
- Create: `crates/bic-gui/src/main.rs`, `crates/bic-gui/Cargo.toml`
- Test: `crates/bic-core/tests/purity.rs`

**Interfaces:**
- Produces: a buildable workspace. `bic-core::VERSION: &str`, and the ability to run `cargo check -p bic-core --target wasm32-unknown-unknown`.

- [ ] **Step 1: Write the workspace manifests**

Root `Cargo.toml` declares `members = ["crates/*"]`, `resolver = "2"`, a `[workspace.package]` block (`edition = "2021"`, `version = "0.1.0"`, `license = "MIT OR Apache-2.0"`), `[workspace.dependencies]`, and the release profile from Global Constraints. Include in `[workspace.dependencies]`: `anyhow`, `thiserror`, `serde` (with `derive`), `serde_json`, `image`, `fast_image_resize`, `mozjpeg`, `oxipng`, `imagequant`, `webp`, `lopdf`, `rayon`, `clap` (with `derive`), `time` (with `formatting`), and the dev-deps `tempfile`, `toml`, `assert_cmd`. `rust-toolchain.toml` pins `channel = "stable"` and `targets = ["wasm32-unknown-unknown"]`. `.gitignore` covers `/target`.

- [ ] **Step 2: Write the four crate stubs**

`bic-core/src/lib.rs` is `pub const VERSION: &str = env!("CARGO_PKG_VERSION");`. `bic-ipc/src/lib.rs` is empty. `bic-cli/src/main.rs` is `fn main() { std::process::exit(2); }`. `bic-gui/src/main.rs` prints `"bic-gui: not implemented in M0"` to stderr and exits 2.

- [ ] **Step 3: Write the purity test**

```rust
// crates/bic-core/tests/purity.rs
#[test]
fn core_has_no_platform_branches() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
    assert!(!src.contains("cfg(windows)"));
    assert!(!src.contains("cfg(unix)"));
}
```

- [ ] **Step 4: Verify the purity gate actually gates**

Run: `cargo check -p bic-core --target wasm32-unknown-unknown`
Expected: PASS (compiles). This is the real gate — the test above only guards `lib.rs` and is a cheap tripwire.

- [ ] **Step 5: Verify the workspace builds and tests run**

Run: `cargo build --workspace && cargo test -p bic-core`
Expected: both succeed; `purity.rs` passes.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml rust-toolchain.toml .gitignore crates/
git commit -m "chore: scaffold cargo workspace with wasm purity gate"
```

---

### Task 2: The frozen contract types

**Files:**
- Create: `crates/bic-ipc/src/lib.rs`
- Create: `crates/bic-core/src/policy.rs` (the `Class` enum only — Task 4 fills in the rest)
- Test: `crates/bic-ipc/tests/roundtrip.rs`

**Interfaces:**
- Produces: every type the shell integrations and the CLI agree on.
  ```rust
  pub const SCHEMA: u32 = 1;
  pub struct Request { pub schema: u32, pub action: Action, pub target_bytes: u64,
                       pub policy: PolicyChoice, pub paths: Vec<PathBuf>, pub origin: Origin }
  pub enum Action { Preset, Custom, MergePdf }
  pub enum PolicyChoice { Auto, Document, Photo }
  pub enum Origin { WinShell, Nautilus, Direct, Cli }
  pub struct JobReport { pub schema: u32, pub started_at: String, pub duration_ms: u64,
                         pub files: Vec<FileReport> }
  pub struct FileReport { pub input: String, pub output: Option<String>, pub status: Status,
                          pub in_bytes: u64, pub out_bytes: Option<u64>, pub target_bytes: u64,
                          pub reached: bool, pub min_achievable_bytes: Option<u64>,
                          pub policy: Class, pub params: Params, pub warnings: Vec<Warning> }
  pub enum Status { Ok, Failed, Unreachable, Skipped }
  pub enum Warning { SignatureInvalidated, Encrypted, AnimatedRefused, UnsupportedFormat }
  pub struct Params { pub tier: Option<u8>, pub quality: Option<u8>,
                      pub scale: Option<f32>, pub dpi: Option<u32> }
  ```
  `Class` is re-exported from `bic-core`; `bic-ipc` depends on `bic-core` for it (this direction is fine — `bic-core` must not depend on `bic-ipc`).
  Serialization is `snake_case` for enums, `camelCase`-free (field names as written).

- [ ] **Step 1: Write the failing round-trip test**

```rust
// crates/bic-ipc/tests/roundtrip.rs
use bic_ipc::*;

#[test]
fn request_roundtrips_through_json() {
    let r = Request { schema: SCHEMA, action: Action::Preset, target_bytes: 512_000,
                      policy: PolicyChoice::Auto, origin: Origin::WinShell,
                      paths: vec!["C:\\Users\\me\\transcript.pdf".into()] };
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"action\":\"preset\""));
    assert!(json.contains("\"target_bytes\":512000"));
    assert_eq!(serde_json::from_str::<Request>(&json).unwrap().paths, r.paths);
}

#[test]
fn report_roundtrips_with_warnings() {
    let rep = JobReport { schema: SCHEMA, started_at: "2026-11-23T10:00:00Z".into(),
        duration_ms: 1234, files: vec![FileReport {
            input: "a.pdf".into(), output: Some("a-compressed.pdf".into()),
            status: Status::Ok, in_bytes: 12_582_912, out_bytes: Some(491_520),
            target_bytes: 512_000, reached: true, min_achievable_bytes: Some(410_000),
            policy: Class::Document,
            params: Params { tier: Some(1), quality: Some(78), scale: Some(1.0), dpi: Some(150) },
            warnings: vec![Warning::SignatureInvalidated] }] };
    let json = serde_json::to_string(&rep).unwrap();
    assert!(json.contains("\"signature_invalidated\""));
    assert_eq!(serde_json::from_str::<JobReport>(&json).unwrap().files.len(), 1);
}

#[test]
fn rejects_unknown_schema_major() {
    assert!(Request::check_schema(99).is_err());
    assert!(Request::check_schema(SCHEMA).is_ok());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-ipc`
Expected: FAIL — `bic_ipc` has no `Request`.

- [ ] **Step 3: Implement the types in `crates/bic-ipc/src/lib.rs`**

First create `crates/bic-core/src/policy.rs` containing only `#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] pub enum Class { Document, Photo }` and export it from `bic-core/src/lib.rs`. Task 4 adds the rest of that file.

Then derive `Serialize, Deserialize, Debug, Clone, PartialEq` on the contract types. Add `#[serde(rename_all = "snake_case")]` to `Action`, `PolicyChoice`, `Origin`, `Status`, `Warning`. Add:
```rust
pub struct SchemaError(pub u32);
impl Request { pub fn check_schema(found: u32) -> Result<(), SchemaError> }
```
which returns `Err(SchemaError(found))` when `found != SCHEMA`. Add `Params::default()` returning all `None`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-ipc`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-ipc
git commit -m "feat(ipc): freeze request and report contract at schema 1"
```

---

### Task 3: Format sniffing and probing

**Files:**
- Create: `crates/bic-core/src/probe.rs`
- Modify: `crates/bic-core/src/lib.rs`
- Test: `crates/bic-core/src/probe.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `bic_core::policy::Class` (Task 4 defines it; declare `Class` in `policy.rs` first if implementing out of order).
- Produces:
  ```rust
  pub enum Kind { Jpeg, Png, WebP, Pdf, Unsupported }   // derive Default (Jpeg is fine)
  pub struct Probe { pub kind: Kind, pub width: u32, pub height: u32,
                     pub pages: Option<u32>, pub encrypted: bool, pub signed: bool,
                     pub animated: bool, pub exif_make: Option<String>,
                     pub byte_len: u64 }
  pub fn sniff(bytes: &[u8]) -> Kind;
  pub fn probe(path: &Path) -> anyhow::Result<Probe>;
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn sniffs_by_magic_bytes_not_extension() {
    assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Kind::Jpeg);
    assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), Kind::Png);
    assert_eq!(sniff(b"RIFF\0\0\0\0WEBP"), Kind::WebP);
    assert_eq!(sniff(b"%PDF-1.7"), Kind::Pdf);
    assert_eq!(sniff(b"PK\x03\x04"), Kind::Unsupported);
}

#[test]
fn png_probe_reports_dimensions() {
    let p = probe_bytes(include_bytes!("../../tests/fixtures/tiny.png")).unwrap();
    assert_eq!(p.kind, Kind::Png);
    assert_eq!((p.width, p.height), (4, 4));
    assert!(!p.animated);
}

#[test]
fn webp_probe_detects_animation() {
    let p = probe_bytes(include_bytes!("../../tests/fixtures/anim.webp")).unwrap();
    assert!(p.animated);
}
```

Add `pub fn probe_bytes(bytes: &[u8]) -> anyhow::Result<Probe>` so tests need no filesystem. Generate the two fixtures in Step 3 with a one-off command and commit them.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core probe`
Expected: FAIL — no `sniff`.

- [ ] **Step 3: Implement `sniff`, `probe_bytes`, `probe`**

Derive `Default` on both types (`#[default] Jpeg` on `Kind`; `Probe`'s fields are all `Default`-able). Magic-byte dispatch; dimensions from `image::ImageReader::new(Cursor)` for images, and from the `MediaBox` of page 1 for PDF (parse in Task 15 — until then return `pages: None`, `width: 0`). Animation: `WEBP` chunk `ANIM` present; PNG `acTL` chunk present. `exif_make` via `exif::Reader` on JPEG/WebP. Create the fixtures as checked-in binary files (a 4×4 PNG and a 2-frame WebP), generated by a throwaway script — no example binary is part of this plan.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core probe`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/probe.rs crates/bic-core/tests/fixtures
git commit -m "feat(core): magic-byte format sniffing with dimensions and animation detection"
```

---

### Task 4: Quality policy and content classification

**Files:**
- Create: `crates/bic-core/src/policy.rs`
- Modify: `crates/bic-core/src/lib.rs`
- Test: `crates/bic-core/src/policy.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces:
  ```rust
  pub enum Class { Document, Photo }
  pub enum Subsampling { Y444, Y420 }
  pub struct Policy { pub q_floor: u8, pub q_max: u8, pub s_floor: f32, pub subsampling: Subsampling }
  pub fn policy_for(class: Class) -> Policy;
  pub fn policy_lower(class: Class) -> Policy;
  pub fn classify(probe: &Probe, pixels: Option<&Rgb8Image>) -> Class;
  pub fn is_graphic_like(img: &Rgb8Image) -> bool;
  pub struct Rgb8Image { pub w: u32, pub h: u32, pub data: Vec<u8> }
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn document_and_photo_policies_match_spec() {
    let d = policy_for(Class::Document);
    assert_eq!((d.q_floor, d.q_max), (70, 92));
    assert_eq!(d.s_floor, 0.50);
    assert_eq!(d.subsampling, Subsampling::Y444);

    let p = policy_for(Class::Photo);
    assert_eq!((p.q_floor, p.q_max), (60, 88));
    assert_eq!(p.s_floor, 0.30);
    assert_eq!(p.subsampling, Subsampling::Y420);
}

#[test]
fn lower_tier_policy_matches_spec() {
    let l = policy_lower(Class::Document);
    assert_eq!((l.q_floor, l.s_floor), (25, 0.15));
}

#[test]
fn pdf_is_always_a_document() {
    let p = Probe { kind: Kind::Pdf, ..Default::default() };
    assert_eq!(classify(&p, None), Class::Document);
}

#[test]
fn exif_camera_make_implies_photo() {
    let p = Probe { kind: Kind::Jpeg, exif_make: Some("Apple".into()), ..Default::default() };
    assert_eq!(classify(&p, Some(&solid(640, 480))), Class::Photo);
}

#[test]
fn flat_screenshot_with_few_colours_implies_document() {
    let p = Probe { kind: Kind::Png, ..Default::default() };
    assert_eq!(classify(&p, Some(&screenshot_like())), Class::Document);
}
```

`solid(w,h)` and `screenshot_like()` are test helpers building `Rgb8Image`s. `Probe` needs `Default` — derive it.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core policy`
Expected: FAIL.

- [ ] **Step 3: Implement**

`policy_for`/`policy_lower` are literal tables — copy the values from Global Constraints. `classify`: `Kind::Pdf` → `Document` unconditionally; the pixel path calls the shared `is_graphic_like`. Otherwise, if `exif_make.is_some()` → `Photo`. Else if pixels present: count distinct colours on a 256×256 nearest-neighbour spatial sample; `< 50_000` distinct **and** mean saturation `< 0.15` → `Document`, else `Photo`. If pixels absent, use `Document` (the safe failure mode per spec §7.3).

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core policy`
Expected: 5 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/policy.rs
git commit -m "feat(core): document/photo policy tables and classifier"
```

---

### Task 5: The convergence search — quality axis

**Files:**
- Create: `crates/bic-core/src/search.rs`
- Test: `crates/bic-core/src/search.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `Policy` from Task 4.
- Produces:
  ```rust
  pub struct SearchCfg { pub q_lo: u8, pub q_max: u8, pub s_lo: f32,
                         pub headroom_frac: f32, pub headroom_min: usize }
  pub fn budget(target: u64, cfg: &SearchCfg) -> usize;
  pub trait SizeProbe {
      fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize>;
  }
  pub struct Outcome { pub q: u8, pub scale: f32, pub bytes: usize }
  pub enum SearchError { Infeasible { min_achievable: usize } }
  pub fn converge(probe: &mut dyn SizeProbe, budget: usize, cfg: &SearchCfg) -> Result<Outcome, SearchError>;
  ```

- [ ] **Step 1: Write the failing tests**

```rust
/// size = k * w * h * s^2 * q^1.5  — monotone in both arguments.
struct Model { w: u32, h: u32, k: f64 }
impl SizeProbe for Model {
    fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize> {
        let s = scale as f64;
        Ok((self.k * self.w as f64 * self.h as f64 * s * s * (q as f64).powf(1.5)) as usize)
    }
}
fn cfg() -> SearchCfg { SearchCfg { q_lo: 60, q_max: 88, s_lo: 0.30,
                                    headroom_frac: 0.02, headroom_min: 2048 } }

#[test]
fn budget_subtracts_the_larger_of_two_kib_and_two_percent() {
    assert_eq!(budget(100_000, &cfg()), 97_952);
    assert_eq!(budget(10_000, &cfg()), 7_952);
}

#[test]
fn finds_the_maximal_quality_that_fits_at_full_scale() {
    let mut m = Model { w: 2000, h: 2000, k: 1.0 };
    // at s=1: size = 4e6 * q^1.5; q=80 -> ~2.86e9, so target 3e9 leaves q*=81
    let out = converge(&mut m, 3_000_000_000, &cfg()).unwrap();
    assert_eq!(out.scale, 1.0);
    assert!(m.size(out.q, 1.0).unwrap() <= 2_940_000_000);
    assert!(m.size(out.q + 1, 1.0).unwrap() > 2_940_000_000);
}

#[test]
fn never_returns_quality_below_the_floor() {
    let mut m = Model { w: 2000, h: 2000, k: 1.0 };
    let out = converge(&mut m, 2_000_000_000, &cfg()).unwrap();
    assert!(out.q >= 60);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core search`
Expected: FAIL.

- [ ] **Step 3: Implement `budget` and the quality phase of `converge`**

`budget`: `let h = ((target as f64 * cfg.headroom_frac) as usize).max(cfg.headroom_min); (target as usize).saturating_sub(h)`. `converge` step 0: `probe.size(cfg.q_lo, cfg.s_lo)?`; if `> budget` return `Err(Infeasible { min_achievable })`. Then bisect `q` in `[q_lo, q_max]` at `scale = 1.0`, 8 iterations, keeping the invariant "lo always fits". Return the final `lo` with its cached size. Resolution phase lands in Task 6 — for now, if even `q_lo` at `scale 1.0` does not fit, return `Err(Infeasible)` with the size at `(q_lo, s_lo)`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core search`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/search.rs
git commit -m "feat(core): budget accounting and quality-axis convergence search"
```

---

### Task 6: The convergence search — resolution fallback and unreachability

**Files:**
- Modify: `crates/bic-core/src/search.rs`
- Test: `crates/bic-core/src/search.rs`

**Interfaces:**
- Produces: `converge` fully implemented per spec §6.2 steps 2–5.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn drops_resolution_when_the_quality_floor_does_not_fit() {
    let mut m = Model { w: 4000, h: 4000, k: 1.0 };
    // at q=60,s=1: 16e6 * 464 ≈ 7.4e9 — far too big; at s=0.3 it is ≈6.7e8
    let out = converge(&mut m, 800_000_000, &cfg()).unwrap();
    assert!(out.scale < 1.0);
    assert!(out.scale >= 0.30);
    assert_eq!(out.q, 60);
    assert!(m.size(out.q, out.scale).unwrap() <= 784_000_000);
}

#[test]
fn reports_unreachable_rather_than_violating_the_scale_floor() {
    let mut m = Model { w: 8000, h: 8000, k: 1.0 };
    // even at (60, 0.30) this is ~2.7e9 bytes
    match converge(&mut m, 50_000_000, &cfg()) {
        Err(SearchError::Infeasible { min_achievable }) => {
            assert_eq!(min_achievable, m.size(60, 0.30).unwrap());
        }
        other => panic!("expected Infeasible, got {other:?}"),
    }
}

#[test]
fn recovers_headroom_by_raising_quality() {
    let mut m = Model { w: 1000, h: 1000, k: 1.0 };
    let out = converge(&mut m, 1_000_000_000, &cfg()).unwrap();
    // 1e6 * q^1.5 <= 9.8e8 => q <= ~98, so q_max=88 binds
    assert_eq!(out.q, 88);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core search`
Expected: the two new tests FAIL (`reports_unreachable...` currently returns `Err` with the wrong `min_achievable`, since Task 5 used `(q_lo, s_lo)` — verify; if it already matches, tighten the test to assert the exact equality).

- [ ] **Step 3: Implement steps 2–5**

If `q_lo` at `scale 1.0` does not fit: compute `s0 = sqrt(budget / size(q_lo, 1.0))`, clamp to `[s_lo, 1.0]`, then bisect `scale` in log-space for 4 iterations at `q = q_lo`. Then up to 2 upward quality nudges at the found scale (+4, +2, keeping the invariant). Then headroom recovery: while `budget - bytes > budget as f64 * 0.12` and `q < q_max`, try `q + 4` then `q + 2`. Then verification: if the final `bytes > budget`, decrement `q` by 3 up to 3 times, then multiply `scale` by 0.95 once. Cache `(q, scale, bytes)` from the last probe call and return it.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core search`
Expected: 6 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/search.rs
git commit -m "feat(core): resolution fallback, headroom recovery, unreachable reporting"
```

---

### Task 7: Image decode — orientation, colour, alpha

**Files:**
- Create: `crates/bic-core/src/image/mod.rs`, `crates/bic-core/src/image/decode.rs`
- Modify: `crates/bic-core/src/lib.rs`
- Test: `crates/bic-core/src/image/decode.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Decoded { pub w: u32, pub h: u32, pub rgba: Vec<u8>,
                       pub had_alpha: bool, pub icc: Option<Vec<u8>> }
  pub fn decode(bytes: &[u8]) -> anyhow::Result<Decoded>;
  pub fn flatten_on_white(d: &Decoded) -> Rgb8Image;
  pub fn icc_is_srgb(icc: &[u8]) -> bool;
  ```
  `decode` applies EXIF orientation to the pixels and returns them already upright.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn applies_exif_orientation_before_returning_pixels() {
    // 4x2 image, orientation 6 (rotate 90 CW) -> expect 2x4
    let d = decode(include_bytes!("../../tests/fixtures/orient6.jpg")).unwrap();
    assert_eq!((d.w, d.h), (2, 4));
}

#[test]
fn reports_alpha_presence() {
    assert!(decode(include_bytes!("../../tests/fixtures/rgba.png")).unwrap().had_alpha);
    assert!(!decode(include_bytes!("../../tests/fixtures/tiny.png")).unwrap().had_alpha);
}

#[test]
fn flattening_composites_transparent_pixels_onto_white() {
    let d = decode(include_bytes!("../../tests/fixtures/rgba.png")).unwrap();
    let flat = flatten_on_white(&d);
    assert_eq!(flat.data.len(), (flat.w * flat.h * 3) as usize);
    assert_eq!(&flat.data[0..3], &[255, 255, 255]);
}
```

Fixtures: `orient6.jpg` (a 4×2 image with EXIF tag 0x0112 = 6), `rgba.png` (2×2, fully transparent), `tiny.png` (4×4 opaque). Commit them.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core image::decode`
Expected: FAIL.

- [ ] **Step 3: Implement**

Decode with `image::load_from_memory` → `to_rgba8()`. Read EXIF via `exif::Reader` on the raw bytes; map orientation 1–8 to a transform and apply it with `image::imageops::{rotate90, rotate180, rotate270, flip_horizontal, flip_vertical}`. `had_alpha` = any pixel with `a < 255`. `flatten_on_white` composites `src over white` with integer math: `out = (src * a + 255 * (255 - a)) / 255`. `icc_is_srgb` compares against the sRGB profile bytes prefix (`\0\0\x02\x0c` length + `"RGB "` colour space marker) — a byte compare, not a colour-science check.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core image::decode`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/image crates/bic-core/tests/fixtures
git commit -m "feat(core): image decode with EXIF orientation and alpha handling"
```

---

### Task 8: JPEG encoding and `ImageProbe`

**Files:**
- Create: `crates/bic-core/src/image/resize.rs`, `crates/bic-core/src/image/jpeg.rs`, `crates/bic-core/src/image/probe.rs`
- Test: `crates/bic-core/src/image/probe.rs`

**Interfaces:**
- Consumes: `SizeProbe`, `SearchCfg` (Tasks 5–6); `Policy`, `Subsampling` (Task 4); `Decoded` (Task 7).
- Produces:
  ```rust
  pub fn resize_rgb(img: &Rgb8Image, scale: f32) -> Rgb8Image;
  pub fn encode_jpeg(img: &Rgb8Image, q: u8, sub: Subsampling) -> anyhow::Result<Vec<u8>>;
  pub struct ImageProbe { /* decoded pixels + format + last encode cache */ }
  impl ImageProbe {
      pub fn new(bytes: &[u8]) -> anyhow::Result<Self>;
      pub fn take_encoded(&mut self) -> Option<Vec<u8>>;
  }
  impl SizeProbe for ImageProbe { /* memoises on (q, scale) */ }
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn jpeg_flattens_alpha_onto_white() {
    let d = decode(include_bytes!("../../tests/fixtures/rgba.png")).unwrap();
    let rgb = flatten_on_white(&d);
    let out = encode_jpeg(&rgb, 80, Subsampling::Y444).unwrap();
    assert_eq!(&out[0..2], &[0xFF, 0xD8]);       // SOI
    assert_eq!(&out[out.len() - 2..], &[0xFF, 0xD9]); // EOI
    let back = decode(&out).unwrap();
    assert_eq!((back.w, back.h), (rgb.w, rgb.h));
    assert_eq!(&back.rgba[0..3], &[255, 255, 255]); // transparent became white
}

#[test]
fn cmyk_jpeg_is_converted_to_rgb_not_misinterpreted() {
    let d = decode(include_bytes!("../../tests/fixtures/cmyk.jpg")).unwrap();
    let rgb = flatten_on_white(&d);
    // Adobe CMYK JPEG of a mid-grey patch; a naive RGB read gives a strong cast.
    let (r, g, b) = (rgb.data[0], rgb.data[1], rgb.data[2]);
    assert!(r.abs_diff(g) < 12 && g.abs_diff(b) < 12,
            "expected neutral grey, got ({r},{g},{b})");
}

#[test]
fn probe_is_monotone_in_quality_and_scale() {
    let mut p = ImageProbe::new(include_bytes!("../../tests/fixtures/photo.jpg")).unwrap();
    let a = p.size(40, 1.0).unwrap();
    let b = p.size(80, 1.0).unwrap();
    let c = p.size(80, 0.5).unwrap();
    assert!(a < b);
    assert!(c < b);
}

#[test]
fn take_encoded_returns_the_bytes_for_the_last_probe() {
    let mut p = ImageProbe::new(include_bytes!("../../tests/fixtures/photo.jpg")).unwrap();
    let n = p.size(70, 0.5).unwrap();
    let out = p.take_encoded().unwrap();
    assert_eq!(out.len(), n);
    assert!(p.take_encoded().is_none());
}
```

Add a `cmyk.jpg` fixture (4-component Adobe JPEG, neutral patch) and `photo.jpg`.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core image::probe`
Expected: FAIL.

- [ ] **Step 3: Implement**

`resize_rgb` uses `fast_image_resize::Resizer` with `FilterType::Lanczos3`; no-op when `scale == 1.0`. `encode_jpeg` uses `mozjpeg::Compress`, `quality = q`, `chroma_subsampling` from `Subsampling`, and **converts CMYK/YCCK inputs to RGB before encoding** (mozjpeg's `ColorSpace::JCS_CMYK` must never be emitted from an RGB buffer — if the decoded buffer came from a 4-channel source, `image`'s `to_rgba8` already converted it; assert `pixels.len() == w*h*3`). `ImageProbe` holds `Rgb8Image`, the output `Kind`, and `Option<(u8, f32, Vec<u8>)>`; `size()` checks the cache, else resizes + encodes + stores.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core image::probe`
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/image crates/bic-core/tests/fixtures
git commit -m "feat(core): jpeg encoder and ImageProbe size oracle"
```

---

### Task 9: PNG ladder

**Files:**
- Create: `crates/bic-core/src/image/png.rs`
- Test: `crates/bic-core/src/image/png.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct PngRung { pub max_colors: Option<u16>, pub scale: f32 }
  pub fn ladder(class: Class) -> Vec<PngRung>;
  pub fn encode_png(rgba: &[u8], w: u32, h: u32, rung: &PngRung) -> anyhow::Result<Vec<u8>>;
  ```
  `is_graphic_like` comes from `policy.rs` (Task 4); import it, do not redefine it.
  `ladder(Document)` = lossless, 256, 128, 64, 32, 16 colours, then the same rungs at scales 0.85/0.7/0.55/0.4. `ladder(Photo)` = lossless only, then scales 0.85/0.7/0.55/0.4 at lossless.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn document_ladder_starts_lossless_and_ends_with_palette_plus_scale() {
    let l = ladder(Class::Document);
    assert_eq!(l[0], PngRung { max_colors: None, scale: 1.0 });
    assert!(l.iter().any(|r| r.max_colors == Some(256)));
    assert!(l.iter().any(|r| r.scale < 0.5));
}

#[test]
fn photo_ladder_never_quantises() {
    assert!(ladder(Class::Photo).iter().all(|r| r.max_colors.is_none()));
}

#[test]
fn lossless_rung_is_byte_identical_to_input_pixels() {
    let png = include_bytes!("../../tests/fixtures/tiny.png");
    let d = decode(png).unwrap();
    let out = encode_png(&d.rgba, d.w, d.h, &PngRung { max_colors: None, scale: 1.0 }).unwrap();
    let back = decode(&out).unwrap();
    assert_eq!(back.rgba, d.rgba);
}

#[test]
fn palette_rung_reduces_colour_count_and_size() {
    let d = decode(include_bytes!("../../tests/fixtures/screenshot.png")).unwrap();
    let a = encode_png(&d.rgba, d.w, d.h, &PngRung { max_colors: None, scale: 1.0 }).unwrap();
    let b = encode_png(&d.rgba, d.w, d.h, &PngRung { max_colors: Some(64), scale: 1.0 }).unwrap();
    assert!(b.len() < a.len());
    let back = decode(&b).unwrap();
    let distinct: std::collections::HashSet<_> =
        back.rgba.chunks(4).map(|p| (p[0], p[1], p[2])).collect();
    assert!(distinct.len() <= 64);
}

#[test]
fn graphic_likeness_gates_quantisation() {
    assert!(is_graphic_like(&decode(include_bytes!("../../tests/fixtures/screenshot.png"))
        .map(|d| flatten_on_white(&d)).unwrap()));
    assert!(!is_graphic_like(&decode(include_bytes!("../../tests/fixtures/photo.jpg"))
        .map(|d| flatten_on_white(&d)).unwrap()));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core image::png`
Expected: FAIL.

- [ ] **Step 3: Implement**

Lossless rung: `oxipng::optimize_from_memory` with `Opt::from_preset(2)` and no interlace. Palette rung: `imagequant::new()` → `set_max_colors(n)` → `quantize` → build an `image::codecs::png::PngEncoder` with `ColorType::Rgba8` replaced by an indexed write via `image::ImageBuffer` + `PngEncoder` palette API; then run `oxipng` over the result. `is_graphic_like`: distinct colours on a 256×256 nearest-neighbour sample `< 50_000` and mean saturation `< 0.15` (call `policy::is_graphic_like`, which is defined in Task 4 — do not duplicate the predicate).

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core image::png`
Expected: 5 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/image/png.rs crates/bic-core/tests/fixtures
git commit -m "feat(core): png ladder with lossless and palette rungs"
```

---

### Task 10: WebP encoding

**Files:**
- Create: `crates/bic-core/src/image/webp.rs`
- Modify: `crates/bic-core/src/image/probe.rs` (dispatch on `Kind::WebP`)
- Test: `crates/bic-core/src/image/webp.rs`

**Interfaces:**
- Produces: `pub fn encode_webp(rgb: &Rgb8Image, q: u8, method: u8) -> anyhow::Result<Vec<u8>>`. `ImageProbe` uses `method = 4` during search and re-encodes at `method = 6` for the final bytes.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn webp_output_is_monotone_in_quality() {
    let d = decode(include_bytes!("../../tests/fixtures/photo.jpg")).unwrap();
    let rgb = flatten_on_white(&d);
    let lo = encode_webp(&rgb, 30, 4).unwrap();
    let hi = encode_webp(&rgb, 90, 4).unwrap();
    assert!(lo.len() < hi.len());
    assert_eq!(&lo[0..4], b"RIFF");
    assert_eq!(&lo[8..12], b"WEBP");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core image::webp`
Expected: FAIL.

- [ ] **Step 3: Implement**

`webp::Encoder::from_rgb(&rgb.data, rgb.w, rgb.h).encode(q as f32)` then `.to_vec()`. Note in a comment: `image`'s own WebP encoder is lossless-only, which is why this crate is used. Wire `ImageProbe::size` to dispatch on `Kind`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core image::webp`
Expected: 1 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/image
git commit -m "feat(core): lossy webp encoding"
```

---

### Task 11: Output paths and atomic writes

**Files:**
- Create: `crates/bic-core/src/output.rs`
- Test: `crates/bic-core/src/output.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct NameAllocator { /* per-batch set of claimed paths */ }
  impl NameAllocator {
      pub fn new() -> Self;
      pub fn claim(&mut self, input: &Path, out_dir: Option<&Path>) -> PathBuf;
  }
  pub fn write_atomic(dest: &Path, bytes: &[u8]) -> anyhow::Result<()>;
  pub fn is_writable_dir(dir: &Path) -> bool;
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn names_output_with_compressed_suffix() {
    let mut a = NameAllocator::new();
    assert_eq!(a.claim(Path::new("/x/report.pdf"), None),
               PathBuf::from("/x/report-compressed.pdf"));
}

#[test]
fn disambiguates_repeated_names_within_one_batch() {
    let mut a = NameAllocator::new();
    let first = a.claim(Path::new("/a/report.pdf"), None);
    let second = a.claim(Path::new("/b/report.pdf"), None);
    let third = a.claim(Path::new("/c/report.pdf"), None);
    assert_eq!(first, PathBuf::from("/a/report-compressed.pdf"));
    assert_eq!(second, PathBuf::from("/b/report-compressed-2.pdf"));
    assert_eq!(third, PathBuf::from("/b/report-compressed-3.pdf"));
}

#[test]
fn skips_names_that_already_exist_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("report.pdf");
    std::fs::write(&input, b"x").unwrap();
    std::fs::write(dir.path().join("report-compressed.pdf"), b"x").unwrap();
    let mut a = NameAllocator::new();
    assert_eq!(a.claim(&input, None), dir.path().join("report-compressed-2.pdf"));
}

#[test]
fn atomic_write_leaves_no_partial_file_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.bin");
    write_atomic(&dest, b"hello").unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"hello");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap()
        .filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    assert_eq!(leftovers.len(), 1);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core output`
Expected: FAIL.

- [ ] **Step 3: Implement**

`claim`: stem + `-compressed` + extension; if claimed already **in this allocator** or exists on disk, append `-2`, `-3`, …. The `out_dir` argument relocates the output when given (then disambiguation is by full path). `write_atomic`: write to `<dest>.<pid>.tmp` in the same directory, `File::sync_all`, then `std::fs::rename`; on error, best-effort remove the temp file.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core output`
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/output.rs
git commit -m "feat(core): collision-free output naming and atomic writes"
```

---

### Task 12: The job runner

**Files:**
- Create: `crates/bic-core/src/exec.rs`
- Modify: `crates/bic-core/src/lib.rs`
- Test: `crates/bic-core/src/exec.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  ```rust
  pub struct CancelToken(std::sync::Arc<std::sync::atomic::AtomicBool>);
  impl CancelToken { pub fn new() -> Self; pub fn cancel(&self); pub fn is_cancelled(&self) -> bool }
  pub enum StageName { Analysing, Searching, Encoding, Verifying }
  pub enum Progress {
      FileStarted { index: usize, total: usize, path: PathBuf },
      Stage { index: usize, stage: StageName },
      FileFinished { index: usize, report: FileReport },
      Finished(JobReport),
  }
  pub struct JobOptions { pub target: u64, pub policy: PolicyChoice,
                          pub allow_lower: bool, pub out_dir: Option<PathBuf> }
  pub fn run(inputs: &[PathBuf], opts: &JobOptions, cancel: &CancelToken,
             on: &mut dyn FnMut(Progress)) -> JobReport;
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn compresses_a_jpeg_under_target_and_reports_it() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("photo.jpg");
    std::fs::copy(fixture("photo.jpg"), &src).unwrap();
    let mut events = Vec::new();
    let rep = run(&[src.clone()], &JobOptions { target: 40_000, policy: PolicyChoice::Auto,
                    allow_lower: false, out_dir: None },
                  &CancelToken::new(), &mut |e| events.push(e));
    let f = &rep.files[0];
    assert_eq!(f.status, Status::Ok);
    assert!(f.out_bytes.unwrap() <= 40_000);
    assert!(f.reached);
    assert!(dir.path().join("photo-compressed.jpg").exists());
    assert!(matches!(events.last(), Some(Progress::Finished(_))));
}

#[test]
fn one_bad_file_does_not_fail_the_batch() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("photo.jpg");
    std::fs::copy(fixture("photo.jpg"), &good).unwrap();
    let bad = dir.path().join("broken.pdf");
    std::fs::write(&bad, b"%PDF-1.7 garbage").unwrap();
    let rep = run(&[bad, good], &JobOptions { target: 40_000, policy: PolicyChoice::Auto,
                   allow_lower: false, out_dir: None }, &CancelToken::new(), &mut |_| {});
    assert_eq!(rep.files[0].status, Status::Failed);
    assert_eq!(rep.files[1].status, Status::Ok);
}

#[test]
fn cancellation_stops_before_the_next_file() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.jpg");
    let b = dir.path().join("b.jpg");
    std::fs::copy(fixture("photo.jpg"), &a).unwrap();
    std::fs::copy(fixture("photo.jpg"), &b).unwrap();
    let tok = CancelToken::new();
    let mut n = 0;
    let rep = run(&[a, b], &JobOptions { target: 40_000, policy: PolicyChoice::Auto,
                   allow_lower: false, out_dir: None }, &tok, &mut |e| {
        if let Progress::FileFinished { .. } = e { n += 1; tok.cancel(); }
    });
    assert_eq!(n, 1);
    assert_eq!(rep.files[1].status, Status::Skipped);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core exec`
Expected: FAIL.

- [ ] **Step 3: Implement**

Sequential per file (parallelism across files arrives when the PDF tier lands; a `rayon` pool here would complicate cancellation for no M0 benefit — note this in a comment). Per file: probe → classify → policy (`allow_lower` → `policy_lower`) → dispatch by `Kind` → `ImageProbe` + `converge` → `take_encoded` → `write_atomic`. Map `SearchError::Infeasible` to `Status::Unreachable` with `min_achievable_bytes` set. Emit `Progress` events at each transition. `JobReport.started_at` is RFC3339 from `time::OffsetDateTime::now_utc()`. `duration_ms` from an `Instant` at entry.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core exec`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/exec.rs
git commit -m "feat(core): job runner with progress events and cancellation"
```

---

### Task 13: CLI — target parsing, exit codes, JSON

**Files:**
- Create: `crates/bic-cli/src/main.rs`
- Test: `crates/bic-cli/tests/cli.rs`, `crates/bic-cli/src/main.rs` (unit tests for the parser)

**Interfaces:**
- Consumes: `bic_core::exec::run`, `bic_ipc::JobReport`.
- Produces: `pub fn parse_target(s: &str) -> anyhow::Result<u64>` and the exit-code mapping.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn parses_the_size_forms_people_actually_type() {
    assert_eq!(parse_target("500k").unwrap(), 512_000);
    assert_eq!(parse_target("500 KB").unwrap(), 512_000);
    assert_eq!(parse_target("1 MB").unwrap(), 1_048_576);
    assert_eq!(parse_target("1,5 MB").unwrap(), 1_572_864);
    assert_eq!(parse_target("2mb").unwrap(), 2_097_152);
    assert_eq!(parse_target("102400").unwrap(), 102_400);
    assert!(parse_target("9 KB").is_err());   // below the 10 KB floor
    assert!(parse_target("banana").is_err());
}
```

```rust
// crates/bic-cli/tests/cli.rs
#[test]
fn exit_code_4_when_every_file_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("big.jpg");
    std::fs::copy(fixture("photo.jpg"), &f).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["compress", "--target", "10kb", "--"])
        .arg(&f).output().unwrap();
    assert_eq!(out.status.code(), Some(4), "stderr: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn json_mode_emits_a_parseable_report() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("photo.jpg");
    std::fs::copy(fixture("photo.jpg"), &f).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bic"))
        .args(["compress", "--target", "40kb", "--json", "--"]).arg(&f).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let rep: bic_ipc::JobReport = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rep.schema, 1);
    assert!(rep.files[0].reached);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-cli`
Expected: FAIL.

- [ ] **Step 3: Implement**

`clap` derive with a `compress` subcommand and the flags from Global Constraints. `parse_target`: strip spaces, accept a trailing unit (`k`/`kb`/`m`/`mb`, case-insensitive), accept `,` or `.` as the decimal separator, reject `< 10_000`. Exit mapping: all `Ok` → 0; any `Failed` → 3 if nothing produced else 1; all `Unreachable` → 4; mixed `Unreachable` + `Ok` → 1. Human output is a per-file line plus a summary; `--json` suppresses all human output and writes the report to stdout.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-cli`
Expected: 3 passed (1 unit + 2 integration).

- [ ] **Step 5: Commit**

```bash
git add crates/bic-cli
git commit -m "feat(cli): compress subcommand with size parsing, exit codes, json report"
```

---

### Task 14: Corpus and golden tests

**Files:**
- Create: `corpus/manifest.toml`, fixtures under `corpus/`
- Test: `crates/bic-cli/tests/corpus.rs`

**Interfaces:**
- Produces: `corpus/manifest.toml`, one entry per fixture:
  ```toml
  [[case]]
  file = "scanned.pdf"
  target = "500kb"
  expect_reached = true
  expect_max_bytes = 512000
  expect_pages = 12
  expect_warnings = []
  ```

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn every_corpus_case_meets_its_assertions() {
    let manifest: Manifest = toml::from_str(&std::fs::read_to_string(corpus("manifest.toml")).unwrap()).unwrap();
    for case in manifest.case {
        let out = run_bic(&case);
        let rep = parse_json(&out);
        assert_eq!(rep.files[0].reached, case.expect_reached, "{}", case.file);
        if let Some(max) = case.expect_max_bytes {
            assert!(rep.files[0].out_bytes.unwrap() <= max, "{}", case.file);
        }
        if let Some(pages) = case.expect_pages {
            assert_eq!(pdf_page_count(rep.files[0].output.as_ref().unwrap()), pages, "{}", case.file);
        }
    }
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-cli corpus`
Expected: FAIL — no manifest.

- [ ] **Step 3: Assemble the corpus**

At minimum: `scanned.pdf` (image-only, 300 DPI), `thesis.pdf` (text + figures), `form.pdf` (AcroForm fields), `screenshot.png`, `photo.jpg` (12 MP), `tiny.png`, `rgba.png`, `orient6.jpg`, `cmyk.jpg`, `anim.webp`, `encrypted.pdf`, `signed.pdf`, `corrupt.pdf`, `zero.bin`, `cjk-📄-name.pdf`, and one 300-char path. Write the manifest with the values the engine actually produces, then hand-check each one — the manifest is an assertion about correctness, not a snapshot of behaviour.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-cli corpus`
Expected: PASS for every case.

- [ ] **Step 5: Commit**

```bash
git add corpus crates/bic-cli/tests/corpus.rs
git commit -m "test: golden corpus with per-fixture size, page and warning assertions"
```

---

### Task 15: PDF analysis

**Files:**
- Create: `crates/bic-core/src/pdf/mod.rs`, `crates/bic-core/src/pdf/analyse.rs`
- Modify: `crates/bic-core/src/probe.rs` (fill `pages`, `encrypted`, `signed` for PDFs)
- Test: `crates/bic-core/src/pdf/analyse.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct ImageXObject { pub obj_id: (u32, u16), pub pixels: u32, pub width: u32,
                            pub height: u32, pub filter: String, pub bpc: u8,
                            pub colorspace: String, pub has_smask: bool,
                            pub effective_dpi: f32 }
  pub struct PdfAnalysis { pub page_count: u32, pub images: Vec<ImageXObject>,
                           pub image_bytes: u64, pub non_image_bytes: u64,
                           pub has_text: bool, pub encrypted: bool, pub signed: bool }
  pub fn analyse(doc: &lopdf::Document) -> PdfAnalysis;
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn finds_every_image_xobject_and_its_effective_dpi() {
    let doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
    let a = analyse(&doc);
    assert_eq!(a.page_count, 12);
    assert!(!a.images.is_empty());
    assert!(a.images.iter().all(|i| i.effective_dpi > 50.0 && i.effective_dpi < 1200.0));
    assert!(a.image_bytes > a.non_image_bytes);
}

#[test]
fn detects_text_and_signatures() {
    assert!(analyse(&lopdf::Document::load(fixture("thesis.pdf")).unwrap()).has_text);
    assert!(analyse(&lopdf::Document::load(fixture("signed.pdf")).unwrap()).signed);
}

#[test]
fn detects_encryption() {
    assert!(analyse(&lopdf::Document::load(fixture("encrypted.pdf")).unwrap()).encrypted);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::analyse`
Expected: FAIL.

- [ ] **Step 3: Implement**

Walk `doc.objects`; for each stream with `/Subtype /Image`, read `Width`, `Height`, `Filter`, `BitsPerComponent`, `ColorSpace`, and whether an `/SMask` reference exists. Effective DPI: find the `cm` matrix that places the image (walk content streams for the `Do` operator matching the XObject name, tracking the CTM); `dpi = pixels / (placement_pt / 72)`. Fall back to `pixels / 8.5in` when the CTM cannot be resolved, and note the fallback in a comment. `has_text`: any `Tj`/`TJ` operator. `signed`: any `/Type /Sig` object. `encrypted`: `doc.is_encrypted()`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::analyse`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf
git commit -m "feat(pdf): xobject inventory with effective dpi and signature detection"
```

---

### Task 16: PDF tier 0 — structural cleanup

**Files:**
- Create: `crates/bic-core/src/pdf/tier0.rs`
- Test: `crates/bic-core/src/pdf/tier0.rs`

**Interfaces:**
- Produces: `pub fn tier0(doc: &mut lopdf::Document) -> anyhow::Result<()>`, which enables object streams, drops `/Metadata`, `/Thumb`, and unreferenced objects, and leaves content streams byte-identical.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn tier0_shrinks_without_changing_page_count_or_text() {
    let mut doc = lopdf::Document::load(fixture("thesis.pdf")).unwrap();
    let before = std::fs::metadata(fixture("thesis.pdf")).unwrap().len();
    let text_before = extract_text(&doc);
    tier0(&mut doc).unwrap();
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    assert!((out.len() as u64) < before, "expected a shrink, got {} -> {}", before, out.len());
    assert_eq!(extract_text(&lopdf::Document::load_mem(&out).unwrap()), text_before);
}
```

`extract_text` is a test helper: concatenate all `Tj`/`TJ` operands in document order.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::tier0`
Expected: FAIL.

- [ ] **Step 3: Implement**

`doc.compress()` (Flate on uncompressed streams), `doc.prune_objects()` (drops unreferenced), delete `/Metadata` and `/Thumb` from the catalog and pages, and save with `object_streams = true`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::tier0`
Expected: 1 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf/tier0.rs
git commit -m "feat(pdf): tier 0 structural cleanup"
```

---

### Task 17: PDF tier 1 — DCTDecode recompression

**Files:**
- Create: `crates/bic-core/src/pdf/tier1.rs`
- Test: `crates/bic-core/src/pdf/tier1.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Tier1Cfg { pub target_dpi: f32, pub quality: u8 }
  pub fn tier1(doc: &mut lopdf::Document, analysis: &PdfAnalysis, cfg: &Tier1Cfg)
      -> anyhow::Result<Tier1Stats>;
  pub struct Tier1Stats { pub images_rewritten: u32, pub bytes_before: u64, pub bytes_after: u64 }
  ```

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn rewrites_dct_images_and_preserves_page_count() {
    let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
    let a = analyse(&doc);
    let stats = tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 150.0, quality: 75 }).unwrap();
    assert_eq!(stats.images_rewritten as usize, a.images.len());
    assert!(stats.bytes_after < stats.bytes_before);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    assert_eq!(pdf_page_count(&out), 12);
}

#[test]
fn downsizing_a_dct_image_updates_width_and_height_entries() {
    let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
    let a = analyse(&doc);
    let orig = a.images[0].clone();
    tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 150.0, quality: 75 }).unwrap();
    let img = doc.get_object(orig.obj_id).unwrap().as_stream().unwrap();
    let w: i64 = img.dict.get(b"Width").unwrap().as_i64().unwrap();
    assert!(w < orig.width as i64);
    assert!(img.dict.get(b"Filter").unwrap().as_name().unwrap() == b"DCTDecode");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::tier1`
Expected: FAIL.

- [ ] **Step 3: Implement**

For each `ImageXObject` with `filter == "DCTDecode"`: decode via `image`, compute `scale = (target_dpi / effective_dpi).min(1.0)`, resize with `resize_rgb`, re-encode at `cfg.quality` with 4:4:4 for `Document` policy, then replace the stream content and set `/Width`, `/Height`, `/Filter /DCTDecode`, `/ColorSpace /DeviceRGB`, `/BitsPerComponent 8`, and **delete `/DecodeParms`** (stale predictor parameters on a DCT stream corrupt the output). Never touch `/Length` manually — `lopdf` recomputes it.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::tier1`
Expected: 2 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf/tier1.rs
git commit -m "feat(pdf): tier 1 dct image recompression"
```

---

### Task 18: PDF tier 1 — Flate, predictors, SMask, Indexed

**Files:**
- Modify: `crates/bic-core/src/pdf/tier1.rs`
- Test: `crates/bic-core/src/pdf/tier1.rs`

**Interfaces:**
- Produces: the same `tier1` signature, extended to `FlateDecode` images (with PNG predictors), `/SMask` streams, and `Indexed` colours.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn recompresses_flate_encoded_images() {
    let mut doc = lopdf::Document::load(fixture("flate-images.pdf")).unwrap();
    let a = analyse(&doc);
    let stats = tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 150.0, quality: 75 }).unwrap();
    assert!(stats.images_rewritten >= 1);
    assert!(stats.bytes_after < stats.bytes_before);
}

#[test]
fn preserves_smask_so_transparency_survives() {
    let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
    let a = analyse(&doc);
    let smask_before = first_smask_len(&doc, &a);
    tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 150.0, quality: 75 }).unwrap();
    let smask_after = first_smask_len(&doc, &a);
    assert!(smask_after > 0, "smask was dropped");
    assert!(smask_after <= smask_before);
}

#[test]
fn recompressing_a_png_predictor_image_round_trips_pixels() {
    let mut doc = lopdf::Document::load(fixture("predictor.pdf")).unwrap();
    let a = analyse(&doc);
    let before = decode_xobject(&doc, a.images[0].obj_id);
    tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 100_000.0, quality: 92 }).unwrap();
    let after = decode_xobject(&doc, a.images[0].obj_id);
    assert_eq!((after.w, after.h), (before.w, before.h));
    // mean per-channel difference must be small at near-lossless settings
    let diff: u64 = before.rgba.iter().zip(&after.rgba).map(|(a, b)| a.abs_diff(*b) as u64).sum();
    assert!(diff / before.rgba.len() as u64 < 12);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::tier1`
Expected: the three new tests FAIL.

- [ ] **Step 3: Implement**

Flate: inflate, undo PNG predictors using `/DecodeParms /Predictor` (2 = TIFF, 10–15 = PNG per-row filter bytes), assemble RGB/RGBA per `/ColorSpace` (`DeviceRGB`, `DeviceGray`, `DeviceCMYK`, `Indexed` with `/Lookup` expansion), then treat as a DCT candidate. `/SMask`: re-encode the alpha plane as a `DeviceGray` `FlateDecode` stream at the same reduced dimensions and re-point the parent's `/SMask`. `Indexed`: expand to RGB before re-encoding, then write `/ColorSpace /DeviceRGB`.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::tier1`
Expected: 5 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf/tier1.rs
git commit -m "feat(pdf): tier 1 flate/predictor/smask/indexed image support"
```

---

### Task 19: PDF tier 1 — inline images and Form XObject recursion

**Files:**
- Modify: `crates/bic-core/src/pdf/tier1.rs`, `crates/bic-core/src/pdf/analyse.rs`
- Test: `crates/bic-core/src/pdf/tier1.rs`

**Interfaces:**
- Produces: `analyse` and `tier1` both recurse into `/XObject` `/Form` resources; inline images (`BI … ID … EI`) are inventoried and rewritten.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn finds_and_rewrites_an_inline_image_nested_in_a_form_xobject() {
    let mut doc = lopdf::Document::load(fixture("nested-inline.pdf")).unwrap();
    let a = analyse(&doc);
    assert_eq!(a.images.iter().filter(|i| i.filter == "inline").count(), 1,
               "inline image inside a Form XObject was missed");
    let stats = tier1(&mut doc, &a, &Tier1Cfg { target_dpi: 150.0, quality: 75 }).unwrap();
    assert!(stats.images_rewritten >= 1);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::tier1`
Expected: FAIL — the inline image is not detected.

- [ ] **Step 3: Implement**

`analyse`: recurse through `Page /Resources /XObject` entries whose `/Subtype` is `/Form`, with a visited-set to survive reference cycles. In each content stream, tokenise for `BI`, then read the dict until `ID`, then scan to the `EI` delimiter (respecting the length implied by `/W`/`/H`/`/BPC`/`/CS` — a naive byte scan for `EI` corrupts binary data containing those bytes; this is the single most common bug in PDF inline-image handling). `tier1` rewrites by replacing the `BI…EI` span with an equivalent `q … cm /ImN Do Q` referencing a newly created image XObject.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::tier1`
Expected: 6 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf
git commit -m "feat(pdf): recurse form xobjects and rewrite inline images"
```

---

### Task 20: PDF DPI search

**Files:**
- Modify: `crates/bic-core/src/pdf/mod.rs`, `crates/bic-core/src/exec.rs`
- Test: `crates/bic-core/src/pdf/mod.rs`

**Interfaces:**
- Produces: `pub fn compress_pdf(bytes: &[u8], target: u64, policy: &Policy, cancel: &CancelToken) -> Result<PdfOutcome, SearchError>` where `PdfOutcome { bytes: Vec<u8>, params: Params }`. `exec::run` dispatches `Kind::Pdf` here.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn hits_the_target_on_a_scanned_pdf_without_losing_pages() {
    let src = std::fs::read(fixture("scanned.pdf")).unwrap();
    let out = compress_pdf(&src, 500_000, &policy_for(Class::Document), &CancelToken::new()).unwrap();
    assert!(out.bytes.len() <= 500_000);
    assert_eq!(pdf_page_count(&out.bytes), 12);
    assert_eq!(out.params.tier, Some(1));
}

#[test]
fn tier0_alone_is_used_when_it_already_fits() {
    let src = std::fs::read(fixture("thesis.pdf")).unwrap();
    let target = src.len() as u64;
    let out = compress_pdf(&src, target, &policy_for(Class::Document), &CancelToken::new()).unwrap();
    assert_eq!(out.params.tier, Some(0));
}

#[test]
fn reports_unreachable_instead_of_overrunning() {
    let src = std::fs::read(fixture("scanned.pdf")).unwrap();
    assert!(matches!(compress_pdf(&src, 20_000, &policy_for(Class::Document), &CancelToken::new()),
                     Err(SearchError::Infeasible { .. })));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::`
Expected: FAIL.

- [ ] **Step 3: Implement**

Order: tier 0 → if fits, return. Else estimate `projected = image_bytes·(dpi/effective_dpi)² + non_image_bytes`; pick a starting `dpi` from the projection; run tier 1; if it fits, do up to 2 upward DPI nudges; else bisect DPI downward (4 probes max) with `q` fixed at the policy floor. If tier 2 is available and enabled, allow it as a final attempt. Return `Infeasible { min_achievable }` from the smallest DPI tried. Check `cancel.is_cancelled()` between tiers.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::`
Expected: 8 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/bic-core/src/pdf crates/bic-core/src/exec.rs
git commit -m "feat(pdf): dpi convergence with tier selection"
```

---

### Task 21: Ghostscript tier 2 — optional, sandboxed

**Files:**
- Create: `crates/bic-core/src/pdf/tier2.rs`
- Modify: `crates/bic-core/src/pdf/mod.rs`
- Test: `crates/bic-core/src/pdf/tier2.rs`

**Interfaces:**
- Produces:
  ```rust
  #[cfg(not(target_arch = "wasm32"))]
  pub fn gs_available() -> Option<PathBuf>;
  #[cfg(not(target_arch = "wasm32"))]
  pub fn tier2(bytes: &[u8], dpi: u32, quality: u8) -> anyhow::Result<Vec<u8>>;
  ```
  On wasm these compile to `None` / `Err`, so the purity gate still passes.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn reports_absence_rather_than_failing() {
    // No assumption about the host: either gs exists and runs, or it is reported absent.
    match gs_available() {
        None => {}
        Some(p) => assert!(p.exists()),
    }
}

#[test]
fn tier2_is_never_reached_when_gs_is_missing() {
    if gs_available().is_some() { return; }
    let src = std::fs::read(fixture("scanned.pdf")).unwrap();
    assert!(tier2(&src, 150, 75).is_err());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::tier2`
Expected: FAIL.

- [ ] **Step 3: Implement**

`gs_available` checks `$BIC_GS_PATH`, then `gswin64c.exe`/`gs` on `PATH` by scanning `std::env::split_paths`. `tier2` writes input to a temp file, runs
`gs -dSAFER -dBATCH -dNOPAUSE -sDEVICE=pdfwrite -dPDFSETTINGS=/ebook -dColorImageResolution=<dpi> -dJPEGQ=<q> -sOutputFile=<tmp> <in>`
with a 120 s timeout and no inherited stdout, reads the output, and cleans up. If the process exits non-zero, return the stderr tail in the error. **Only compiled when not wasm.**

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::tier2`
Expected: 2 passed (vacuously if gs is absent).

- [ ] **Step 5: Verify the purity gate still holds**

Run: `cargo check -p bic-core --target wasm32-unknown-unknown`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/bic-core/src/pdf/tier2.rs
git commit -m "feat(pdf): optional ghostscript tier 2 behind a wasm-safe boundary"
```

---

### Task 22: Merge-to-PDF mode

**Files:**
- Create: `crates/bic-core/src/pdf/merge.rs`
- Modify: `crates/bic-core/src/exec.rs` (add `run_merge`, leaving `JobOptions` and `run()` unchanged)
- Modify: `crates/bic-cli/src/main.rs` (add the `bic merge --target ... -- <images>` subcommand)
- Test: `crates/bic-core/src/pdf/merge.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn merge_images_to_pdf(images: &[Vec<u8>], target: u64, class: Class)
      -> Result<Vec<u8>, SearchError>;
  pub fn run_merge(inputs: &[PathBuf], opts: &JobOptions, cancel: &CancelToken,
                   on: &mut dyn FnMut(Progress)) -> JobReport;
  ```
  One image per page, page size from the image's pixel dimensions at 72 DPI. `run_merge` writes one output file and emits the same `Progress` variants as `run`. `JobOptions::action` is deliberately not added — adding a field would break every `JobOptions` literal in Tasks 12–13.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn merges_three_images_into_three_pages_under_target() {
    let imgs: Vec<Vec<u8>> = ["photo.jpg", "screenshot.png", "tiny.png"].iter()
        .map(|f| std::fs::read(fixture(f)).unwrap()).collect();
    let out = merge_images_to_pdf(&imgs, 900_000, Class::Document).unwrap();
    assert_eq!(pdf_page_count(&out), 3);
    assert!(out.len() <= 900_000);
}

#[test]
fn merge_reports_unreachable_for_an_impossible_target() {
    let imgs = vec![std::fs::read(fixture("photo.jpg")).unwrap(); 4];
    assert!(matches!(merge_images_to_pdf(&imgs, 50_000, Class::Document), Err(SearchError::Infeasible { .. })));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p bic-core pdf::merge`
Expected: FAIL.

- [ ] **Step 3: Implement**

Per image: decode → policy → `ImageProbe` → `converge` with `budget = target / n` → JPEG bytes. Build one page per image with `lopdf`, `MediaBox = [0 0 w*72/96 h*72/96]`, a single `Do` over the image XObject. If any image is `Infeasible`, re-run the whole set with `policy_lower` once before reporting failure (the target is shared, so per-image floors must give way together). Add `run_merge` in `exec.rs` and wire the `merge` subcommand in `bic-cli`, reusing the `JobReport`/exit-code mapping from Task 13.

- [ ] **Step 4: Run to verify it passes**

Run: `cargo test -p bic-core pdf::merge`
Expected: 2 passed.

- [ ] **Step 5: Full suite and gate**

Run: `cargo test --workspace && cargo check -p bic-core --target wasm32-unknown-unknown`
Expected: all green.

- [ ] **Step 6: Commit**

```bash
git add crates/bic-core/src/pdf/merge.rs crates/bic-core/src/exec.rs
git commit -m "feat(pdf): merge images into a single target-size pdf"
```

---

## Self-Review

**Spec coverage.** §6.1 decode-once → Task 8 (`ImageProbe` holds pixels). §6.2 → Tasks 5–6. §6.3 → Task 9. §6.4 tiers 0/1/2 → Tasks 16–21; D3's removal of tier 3 → no task, correct. §6.5 dependency table → Tasks 8–10, 15. §7.2 policy tables → Task 4. §7.3 classifier → Task 4. §7.4 unreachable UX → Tasks 6, 13 (exit 4), 20. §8.1/8.2 contracts → Task 2. §8.3 naming → Task 11. §8.4 config file → **not implemented in M0**; the CLI takes flags instead. This is intentional (config is a GUI concern) and should be recorded when M1 is planned. §11 tests 1–3 → Tasks 5–6, 14. §11 test 4 (cross-platform parity) → CI, not a code task.

**Gap found and accepted:** `corpus/manifest.toml` is hand-written in Task 14 rather than generated, because a generated manifest asserts only that the code does what it currently does.

**Type consistency.** `Class` is defined once in `policy.rs` (Task 4) and re-exported by `bic-ipc` (Task 2 declares the dependency). `Params` is defined in `bic-ipc` and used by `exec` and `pdf/mod.rs` — one definition, no shadowing. `SizeProbe::size` is the only signature the search sees; `ImageProbe::take_encoded` is the only way bytes leave it. `CancelToken` is `Clone` (it wraps an `Arc`) — Task 20's `compress_pdf` takes it by reference and `exec` owns it.

**Proportion.** 22 tasks, spec is 512 lines. Plan is longer than the spec but each task is a signature plus a test, not a transcript — no function bodies except the two algorithms the signatures genuinely do not determine (the bisection and the inline-image `EI` scan).
