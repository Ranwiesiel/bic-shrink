# Built-in Compress — Design Specification

**Status:** Draft for review
**Date:** 2026-11-23
**Owners:** Windows track + core (Ronggo) · Linux track (collaborator)
**Target platforms:** Windows 11 (x64, arm64) · Arch Linux + GNOME Nautilus

---

## 1. Purpose

A lightweight, offline-first file compressor that lives in the operating system's
primary right-click context menu, for the specific job of getting a PDF or image
under a hard upload limit (500 KB / 1 MB / 2 MB) for academic, administrative and
job-portal forms — without uploading the document to a third-party site.

**Success looks like:** a user right-clicks a 12 MB scanned transcript, picks
"To 500 KB", and has a 480 KB `transcript-compressed.pdf` next to the original
within two seconds, with the text still selectable and the page count unchanged.

### Non-goals (MVP)

- Video and audio (FFmpeg lands in Phase 2).
- Batch conversion between formats, OCR, redaction, watermarking.
- Cloud anything. No network code in the shipped product, full stop.
- macOS.

---

## 2. Locked decisions

These are settled. Everything downstream follows from them.

| # | Decision | Consequence |
|---|---|---|
| D1 | **Menu-first.** The context menu carries the preset verbs directly. Presets run **unattended** — no configuration step, no target picker, no policy dialog. A compact progress surface appears immediately and gets out of the way. The full GUI appears only for Custom, for failures that need a decision, and for direct launch (drag-and-drop / CLI). | The menu is a command tree, not a launcher. The cold-start budget applies to a progress skeleton, not to a dialog the user must read and dismiss. |
| D2 | **Ghostscript is optional and runtime-detected. Never bundled, never required.** | Pure-Rust PDF Tier 0/1 is the engine, not the fallback. Windows installer stays license-clean and ~25–35 MB. Arch ships `gs` as `optdepends`. |
| D3 | **No format conversion, ever, in MVP.** No PNG→JPEG/WebP, no PDF rasterization. | "Impossible target" becomes a normal, well-designed outcome rather than a rare error. §7.4 specifies it. Conversion is a future opt-in feature, gated on user demand. |
| D4 | **Quality policy auto-detects by content class (document vs photo), with a visible override.** | The detector must be reliable enough that the preset verbs — which show no UI — produce sane output unattended. §7.5. |
| D5 | **Windows ships in two stages: M3a legacy registry menu, then M3b sparse-package modern menu.** | The COM code is de-risked before package identity, signing and installers enter the picture. |

---

## 3. Product surface

### 3.1 Context menu

```
Compress with Built-in  ▸  To 500 KB
                           To 1 MB
                           To 2 MB
                           Custom…
```

Four verbs. No "last used size" in MVP (it makes the menu position unstable, which
is worse than the saved click).

**Behaviour per verb**

| Verb | UI shown | On success | On unreachable target |
|---|---|---|---|
| `To 500 KB` / `1 MB` / `2 MB` | Compact progress window, opens immediately | Auto-closes after 1.2 s, offers "Show in folder" | Stays open, states the closest achievable size, offers "Try harder…" (opens Custom with the target prefilled and the quality floor unlocked) |
| `Custom…` | Full GUI, target prefilled with the last custom value | Stays open with a result summary | Same, with the "allow lower quality" toggle available |

Preset verbs are **not** silent. A progress window that appears within ~150 ms is
the difference between "it worked" and "did anything happen?". See §9.1.

### 3.2 Invocation contract

The GUI binary is the single entry point for all UI paths. Both platforms'
shell integrations call exactly this and nothing else:

```
bic-gui --request <path-to-request.json>
bic-gui --preset 500k -- <path>...
bic-gui <path>...                      # custom mode, default target
```

The headless CLI exists for testing, scripting and CI:

```
bic compress --target 500k [--policy auto|document|photo]
             [--allow-lower-quality] [--out-dir DIR] [--json] -- <path>...
```

**Exit codes** (shared contract, both binaries):

| Code | Meaning |
|---|---|
| 0 | Every input produced a file within target |
| 1 | Partial: some inputs produced a file, others failed or were unreachable |
| 2 | Usage error |
| 3 | Nothing produced — at least one hard failure (corrupt, locked, permission) |
| 4 | Nothing produced — every input was merely *unreachable* at the current floors |

Codes 3 and 4 are deliberately distinct: 4 is a "offer the user a harder setting"
signal, 3 is a "these files are broken" signal. The GUI branches on this rather
than string-matching a message.

`--json` writes a `JobReport` (§8.2) to stdout. This is the machine-readable
surface your collaborator's tooling and your CI both consume.

---

## 4. Ownership and repository split

Two people, one repo, clean seams.

```
crates/bic-core/          shared — joint ownership, requires both to approve
crates/bic-cli/           shared — the test surface; Ronggo owns, Linux may extend
crates/bic-gui/           shared — Ronggo owns MVP; Linux tweaks by collaborator
crates/bic-ipc/           shared — frozen contract types
crates/bic-win-shell/     Windows only
integrations/windows/     Windows only
integrations/nautilus/    Linux only
packaging/arch/           Linux only
```

**The seam is `bic-ipc` plus the two binaries' argv/JSON contract.** The Nautilus
shim and the `PKGBUILD` need to know nothing about the compression engine; the
compression engine needs to know nothing about either shell. A `CODEOWNERS` file
enforces review routing, and a CI check fails the build if `bic-core` gains a
`cfg(windows)`/`cfg(unix)` branch outside an explicitly whitelisted module.

**CI matrix:** `windows-latest` (build + test + package) and `archlinux:base-devel`
container (build + test + `makepkg` in a clean chroot). Both run `cargo test -p
bic-core` against the same fixture corpus, so a Linux-only regression in the
engine is caught by your CI, not by your friend.

### Open question O1

Your collaborator may want a **native GTK4 front-end** rather than a shared Slint
GUI, which would give a genuinely native GNOME feel at the cost of a second UI
codebase. Recommendation is to start shared and only fork the UI if the Slint
window feels wrong on GNOME — but this is his call, and it should be settled
before M1.

---

## 5. Workspace architecture

```
built-in-compress/
├── Cargo.toml                  # [workspace], workspace lints, profile.release
├── rust-toolchain.toml
├── CODEOWNERS
├── crates/
│   ├── bic-core/               # all logic. no OS API, no UI, no subprocess
│   │   └── src/
│   │       ├── intent.rs       # Target(bytes) | MaxQuality | MergeToPdf{..}
│   │       ├── probe.rs        # cheap sniff: format, dims, pages, encrypted, signed
│   │       ├── plan.rs         # Intent + Probe -> Job
│   │       ├── search.rs       # convergence engine, generic over Codec
│   │       ├── policy.rs       # document/photo classification + thresholds
│   │       ├── image/          # decode · orient · resize · jpeg/png/webp ladders
│   │       ├── pdf/            # analyse · tier0 · tier1 · tier2(gs, optional)
│   │       ├── exec.rs         # run Job, emit Progress, honour Cancel
│   │       └── report.rs       # JobReport
│   ├── bic-cli/                # bin: bic
│   ├── bic-gui/                # bin: bic-gui (Slint)
│   ├── bic-ipc/                # request schema, single-instance, activation
│   └── bic-win-shell/          # cdylib, cfg(windows). THIN LAUNCHER.
├── integrations/
│   ├── windows/  AppxManifest.xml · shell.rc · assets/ · register.ps1 · sign.ps1
│   └── nautilus/ built_in_compress.py
├── packaging/arch/PKGBUILD
├── xtask/                      # GUID stamping, versioned DLL names, dep lint
├── corpus/                     # golden fixtures + expected outcomes (never shipped)
└── docs/
```

### Dependency rules

1. **`bic-core` must compile for `wasm32-unknown-unknown`.** Not shipped — it's an
   enforceable purity test. If the core builds for wasm it provably has no
   subprocess, no OS threading, no platform branching. Runs in CI.
2. **Shell shims depend on nothing.** `bic-win-shell` and the Nautilus script know
   only "there is an exe at this path; hand it these paths". They must not link
   `bic-core`, parse a PDF, or compress a byte. This keeps the COM surface frozen
   forever, makes DLL-locking tolerable, and means an engine bug can never hang
   Explorer or Nautilus.
3. **`search.rs` is generic over a `Codec` trait** (`params -> encoded_len`), so the
   convergence algorithm is unit-tested against a synthetic monotone size model
   with an analytically known optimum. No fixtures, no I/O, microseconds.

### Release profile (from day one)

```toml
[profile.release]
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

No `-C target-cpu=native` (breaks portability for negligible gain).

---

## 6. Compression engine

### 6.1 Invariant: decode once, encode many

Decode → apply EXIF orientation → optionally convert ICC→sRGB → hold `Rgb8` in
memory. The search loop only ever calls the encoder. Re-decoding per probe turns a
1.2 s job into 4 s.

### 6.2 Image convergence algorithm

Objective: **maximise quality subject to `bytes ≤ budget`**, over `(q, s)`.

Two floor pairs, and only one is ever in effect:

| Mode | `q_lo` | `s_lo` |
|---|---|---|
| default (presets and Custom) | `q_floor(policy)` — 70 doc / 60 photo | `s_floor(policy)` — 0.50 / 0.30 |
| `--allow-lower-quality` | 25 | 0.15 |

```
budget = target − max(2 KiB, 2% of target)

0. Feasibility bound:
   encode(q_lo, s_lo) → if > budget: INFEASIBLE (report min_achievable, stop)
   This is the cheapest possible probe and must run first. Never spend
   14 encodes discovering the target is impossible.

1. Quality search at full resolution:
   bisect q ∈ [q_lo, q_max], 8 iterations, s = 1.0
   if the minimum q_lo fits at s = 1.0 → accept → step 4
   (the common case: no downscale needed at all)

2. Otherwise the resolution search, at q = q_lo:
   s₀ = sqrt(budget / size(q_lo, s=1))     # size ∝ s² for photographic content
   bisect s ∈ [s_lo, 1] in log-space, 4 iterations, q = q_lo
   step 0 already proved (q_lo, s_lo) fits, so a solution exists in this bracket

3. Upward quality nudges at the found s (≤2 encodes)

4. Headroom recovery:
   if budget − size > 12% of budget: raise q by 2–4, re-check (≤2 encodes)

5. Verify:
   if out > budget: q −= 3 and retry (≤3×), else s ×= 0.95 and retry once
```

Worst case ~14 encodes ≈ 1.2–1.8 s for 12 MP; typical 8–10 ≈ 900 ms. Files run in
parallel with concurrency `max(1, ncpu/2)` (mozjpeg is single-threaded per encode).

The lower floor pair is **never** enabled implicitly by a preset verb — it requires
an explicit user action (§7.4, step 3).

### 6.3 PNG

No quality knob, so the search is discrete: a rung ladder, first feasible rung
chosen by perceptual score, not by order.

| Rung | Operation | Gated on |
|---|---|---|
| 0 | lossless re-encode (`oxipng`-style) | always |
| 1 | palette 256c + dither (`imagequant`) | graphic-likeness heuristic |
| 2–5 | 128c / 64c / 32c / 16c | graphic-likeness |
| 6+ | downscale 0.85 / 0.7 / 0.55 / 0.4 × rung 0 (photos) or rung 1 (graphics) | always |

Quantising a photograph to 256 colours is a crime; on a screenshot it is nearly
free. The gate is unique-colour count + edge density + mean saturation.

### 6.4 PDF: content-aware tiers

Analyse first (target < 50 ms): parse xref, walk XObjects, record per-image
`{pixels, filter, bpc, colorspace, placement CTM}`. Pixel dimensions ÷ placement
rect gives **effective DPI** — the real quality metric and the search variable.
Also detect: encrypted, digitally signed, has form fields, has text.

| Tier | Operation | Preserves text | Typical win | Dependency |
|---|---|---|---|---|
| 0 | Structural: object streams, drop unreferenced resources, strip metadata/thumbnails | yes | 3–12% | pure Rust (`lopdf`) |
| 1 | Recompress image XObjects: decode → downscale to target effective DPI → re-encode JPEG → rewrite `/Filter /Width /Height /ColorSpace /BitsPerComponent`, `/SMask` handled separately | **exactly** | 60–85% | pure Rust |
| 2 | Ghostscript `-dPDFSETTINGS` + explicit `-dColorImageResolution -dJPEGQ`; adds font subsetting | usually | 60–90% | `gs`, optional |
| ~~3~~ | ~~Rasterize and rebuild~~ | **removed by D3** | — | — |

**Tier 1 is the product.** It is the only path that shrinks a 40-page thesis with
scanned figures without touching a glyph. Complexity is bounded but real: DCTDecode
pass-through, FlateDecode with PNG predictors, `/Decode` arrays, `/SMask` and
`/Mask`, `Indexed` colours, Form XObject recursion, inline images (`BI…ID…EI`).
Budget a week, and a fixture per case.

**Search:** estimate after Tier 0 as
`image_bytes·(dpi_target/effective_dpi)² + non_image_bytes`, pick the cheapest tier
whose projection fits, then bisect on DPI (3–4 probes; the first gives the
exponent α). Cap Ghostscript at 4 invocations — each is 0.5–3 s/page.

**Ghostscript safety:** if present and selected, run it inside a restricted job
object with no network access and a wall-clock timeout. It has a long CVE history
on untrusted input, and "untrusted PDF from a job portal" is the exact input class.

### 6.5 Dependency choices

| Need | Choice | Rationale |
|---|---|---|
| JPEG encode | `mozjpeg` | best bytes-per-quality; 15–30% under libjpeg-class encoders |
| JPEG/PNG decode | `image` (`zune-jpeg`, `png`) | fast, pure Rust |
| Resize | `fast_image_resize` | SIMD, 3–5× faster than `image::resize`; it's in the inner loop |
| PNG optimise | `oxipng` (lib) | lossless, pure Rust |
| PNG quantise | `imagequant` | the single biggest PNG lever |
| WebP lossy | `webp` / `libwebp-sys` | `image`'s own WebP encoder is lossless-only — confirm at scaffold |
| PDF structure | `lopdf` | pure Rust, read+write, xref streams |
| PDF render | none in MVP (Tier 3 removed) | — |
| Ghostscript | runtime-detected subprocess | D2 |

**Bundling:** Windows bundles everything except Ghostscript (mozjpeg/libwebp are
BSD-style, qpdf is Apache-2.0) plus a `THIRD-PARTY-NOTICES.txt`. Arch uses native
`depends=` and `optdepends=('ghostscript:' 'ffmpeg:')`; never vendor shared
libraries in a PKGBUILD.

---

## 7. Policy, feasibility and failure design

### 7.1 Why this section is load-bearing

D1 means presets run unattended, and D3 means "can't reach the target" is a
first-class outcome rather than an edge case. Both put unusual weight on the
policy detector and the failure UX.

### 7.2 Policy model

```rust
struct Policy {
    q_floor: u8,      // below this, drop resolution instead
    q_max: u8,        // above this, no visual benefit, only bytes
    s_floor: f32,     // never downscale below this
    subsampling: Subsampling,
}

// document  → q_floor 70, q_max 92, s_floor 0.50, 4:4:4
// photo     → q_floor 60, q_max 88, s_floor 0.30, 4:2:0 allowed
```

Documents keep 4:4:4 — chroma subsampling destroys coloured text edges, which is
exactly what a scan of a form contains.

### 7.3 Classification heuristic

| Signal | Document | Photo |
|---|---|---|
| Input kind | PDF | — |
| Unique colours | < ~50k | high |
| Mean saturation | low | — |
| Edge density with low colour variance | high (text lines) | — |
| EXIF camera make/model present | — | strong |
| Aspect ratio ≈ A4/Letter | weak positive | — |

Confidence below threshold → fall back to `document` (the safer failure mode:
higher quality floor, less aggressive downscale, larger output that still fits
or fails honestly rather than a visually destroyed page that technically fits).

### 7.4 Unreachable target — the UX contract

1. Feasibility is computed **first**, before any user-visible work.
2. Preset verbs never silently produce an over-budget file. On failure the
   progress window states: *"Can't reach 500 KB. Closest is 610 KB at acceptable
   quality."* with **[Try harder…]** and **[Cancel]**.
3. *Try harder* opens Custom with the target prefilled and
   `--allow-lower-quality` available as a visible toggle labelled honestly
   ("allow heavier quality loss").
4. `bic --json` reports `reached: false` plus `min_achievable_bytes`, with exit
   code 4 (all unreachable) or 1 (mixed batch).
5. If even `q_abs_min` cannot reach the target, the message says so plainly and
   suggests a smaller page range or fewer images. No fake success.

### 7.5 Warnings that must be surfaced, not logged

| Warning | Why |
|---|---|
| `signature_invalidated` | Recompressing a signed PDF breaks the signature. Users submit signed transcripts and offer letters and will not notice. Shown **before** the job starts. |
| `encrypted` | Password prompt, or a specific failure. Ghostscript cannot read encrypted input at all — a silent dead end. |
| `text_preserved: false` | Reserved for future tiers; never emitted in MVP (D3). |

---

## 8. Contracts

### 8.1 Request file (shell integration → GUI)

```json
{
  "schema": 1,
  "action": "preset",
  "target_bytes": 512000,
  "policy": "auto",
  "paths": ["C:\\Users\\me\\transcript.pdf"],
  "origin": "win-shell"
}
```

`origin` ∈ `win-shell` | `nautilus` | `direct` | `cli`. Version bumps are additive;
`schema` is checked and unknown majors are rejected with exit code 2. This file is
the entire interface between the two owners' work.

### 8.2 JobReport

```json
{
  "schema": 1,
  "started_at": "2026-11-23T10:00:00Z",
  "duration_ms": 1234,
  "files": [{
    "input": "...", "output": "...", "status": "ok",
    "in_bytes": 12582912, "out_bytes": 491520,
    "target_bytes": 512000, "reached": true,
    "min_achievable_bytes": 410000,
    "policy": "document",
    "params": { "tier": 1, "dpi": 150, "quality": 78, "scale": 1.0 },
    "warnings": []
  }]
}
```

`status` ∈ `ok` | `failed` | `unreachable` | `skipped`. One bad file never fails
the batch.

### 8.3 Output naming

`report.pdf` → `report-compressed.pdf` → `report-compressed-2.pdf`. **Never
overwrite the input.** Write to a temp file in the destination directory, then
atomic rename — a failed job leaves no partial file.

### 8.4 Configuration

`%APPDATA%\BuiltInCompress\config.toml` / `~/.config/built-in-compress/config.toml`

```toml
[compress]
policy = "auto"          # auto | document | photo
last_custom_target = "1 MB"
keep_original = true     # MVP: always true, field reserved
[ui]
show_in_folder_after = true
```

Menu presets honour `policy` from this file. That is what makes D4's auto-detect
actually usable in the no-UI path.

---

## 9. Platform integration

### 9.1 Progress surface

A compact Slint window (~420×180), first frame = skeleton with file names and an
indeterminate bar. Everything touching the files is deferred to a worker thread
after the first frame. On completion: summary, "Show in folder", auto-close after
1.2 s on full success.

Startup budget (target: first frame ≤ 150 ms, p50):

| Stage | Cost | Control |
|---|---|---|
| create + map + reloc | 20–40 ms warm / 80–150 ms cold | strip, no debug info, `panic=abort` |
| runtime init + **font DB scan** | 20–80 ms | **embed one font, disable system font discovery** |
| GPU surface | 20–60 ms | GL over DX12; software renderer viable for this size |
| first frame | 5–20 ms | small initial tree |

Instrumented from day one: `BIC_TRACE=1` prints `Instant` deltas at six
checkpoints; a bench harness runs 50 launches and reports p50/p95 on named
reference hardware. Without this, the budget is a vibe.

*Resident-agent fallback (~15 ms invocations) is explicitly out of MVP and gated on
measured failure.*

### 9.2 Windows — M3a (legacy registry menu, ships first)

Registry static verb, no COM, no package identity:

```
HKCR\*\shell\BuiltInCompress
    MUIVerb          = "Compress with Built-in"
    Icon             = "<install>\bic-gui.exe,-101"
    SubCommands      = "Bic500kb;Bic1mb;Bic2mb;BicCustom"
    MultiSelectModel = "Player"
    AppliesTo        = "System.FileExtension:=.pdf OR ..."
```

Children live under `HKLM\...\Explorer\CommandStore\shell\` and each has a
`Command` pointing at `bic-gui.exe --preset 500k`.

Notes that matter:

- **`MultiSelectModel = "Player"` is mandatory** for multi-file selection. The
  default (`Document`) invokes the verb once per file and silently degrades the
  batch into N independent runs.
- `AppliesTo` filters unsupported extensions so the menu doesn't appear on a
  `.zip`.
- The shell appends selected paths to the command line; the receiving side must
  parse an argv array, never a string.
- This stage validates the entire core+GUI pipeline on real Explorer in ~a day.

### 9.3 Windows — M3b (modern top-level menu)

Three manifest parts, verified against the current MS Learn contract:

1. COM DLL exporting `DllGetClassObject`/`DllCanUnloadNow`, implementing
   `IClassFactory` + `IExplorerCommand` via `windows-rs`.
2. `com:Extension → windows.comServer → com:SurrogateServer → com:Class`
   (`ThreadingModel="STA"`). The surrogate means the DLL loads into `dllhost.exe`,
   not `explorer.exe` — a crash can't take down the shell.
3. `desktop4:Extension → windows.fileExplorerContextMenus → desktop5:ItemType
   Type="*" → desktop5:Verb Id="…" Clsid="…"`.

Sparse package: `uap10:AllowExternalContent=true`, `Application` with
`uap10:TrustLevel="mediumIL"` and `uap10:RuntimeBehavior="win32App"`, plus
`rescap:runFullTrust` and **`rescap:unvirtualizedResources`**. The latter is not
optional: without it, writes beside the source are silently virtualized into
`LocalState` and users report "it said it worked but there's no file".

`EnumSubCommands` returns the same class with different verb parameters, keyed by
stable unique `GetCanonicalName` values (`bic.to500kb`, …). The manifest registers
one CLSID; children are constructed in-process.

`Invoke` contract: return in < 5 ms; collect paths via
`IShellItemArray::GetDisplayName(SIGDN_FILESYSPATH)` with
`SIGDN_DESKTOPABSOLUTEPARSING` fallback; **write a request JSON and pass
`--request <path>`** rather than argv (500 files × 200 chars exceeds the 32,767
char limit); spawn with `CREATE_BREAKAWAY_FROM_JOB`, falling back on
`ERROR_ACCESS_DENIED` (Explorer/dllhost sit in a job object).

Known costs, budgeted in advance:

| Gotcha | Mitigation |
|---|---|
| `dllhost.exe` locks the DLL | shim changes ~never (Rule 2); dev loop uses versioned filenames or `taskkill /f /im dllhost.exe` |
| Registration doesn't refresh | restart `explorer.exe` after manifest or CLSID changes |
| Dev-mode registration | `Add-AppxPackage -Register` on a loose manifest needs Developer Mode; release signs with a cert whose CN matches `Identity/@Publisher` and installs to `LocalMachine\TrustedPeople` |
| SmartScreen / Defender | a fresh unsigned exe that reads many files and spawns subprocesses looks like ransomware — sign from the first distributable build |
| ARM64 | DLL arch must match Explorer's; two manifests, two packages |
| `GetState` is hot | cache on `IShellItemArray` identity; zero I/O |

### 9.4 Linux — Nautilus

**Chosen: `nautilus-python` shim (option A).** ~45 lines, all logic in the Rust
binary. GNOME's own migration guide recommends exactly this shape for extensions
that need windows: "moving the window and dialogues into a separate program and
having the extension just launch it."

Rejected: a Rust `cdylib` with hand-written GObject FFI (option B) — no generated
bindings exist for `libnautilus-extension`, property names are bound as runtime
strings, `glib-rs` must track the host GLib version on a rolling distro, and every
GNOME ABI bump forces a rebuild-and-debug cycle. That is a permanent maintenance
tax to save 150 ms on a path the user has already committed to.

Nautilus is at **51.1** in Arch `extra` with extension **API 4.1**, which still
provides `Nautilus.Menu` and `Nautilus.MenuItem`, so the submenu is available.
`nautilus-python` is in `extra` and depends on `libnautilus-extension.so=4`.

Implementation constraints for the shim:

- `get_file_items(self, files)` — **no `window` argument** since API 4.0.
- Return `[MenuItem]` with a `Nautilus.Menu` submenu of four items.
- Launch via `Gio.Subprocess` with `DETACHED`; a bare `Popen` leaves zombies
  parented to Nautilus.
- No `stat()`, no I/O in `get_file_items` — it runs on the file manager's UI
  thread. Extension filtering is cheap string work only.
- Write the request JSON and pass `--request` (same contract as Windows).

### 9.5 Arch packaging

Split packages: `built-in-compress` (binaries, `.desktop`, AppStream metainfo) and
`built-in-compress-nautilus` (the `.py` into
`/usr/share/nautilus-python/extensions/`, `depends=('nautilus-python')`).

```
depends      = ('gcc-libs')          # + gtk4/libadwaita only if gtk4-rs
makedepends  = ('cargo' 'rust')
optdepends   = ('ghostscript: Tier-2 PDF compression'
                'ffmpeg: video/audio (phase 2)')
```

Non-negotiables: `cargo vendor` + source replacement + `cargo build --release
--frozen --offline` (clean-chroot builds have no network); a real `check()`
running the CLI against `corpus/`; `appstreamcli validate` on the metainfo. The
subpackage split is what keeps Ghostscript out of the dependency graph of the 95%
case — packaging hygiene and the AGPL firewall in one move.

---

## 10. Edge case policy

| Case | Handling |
|---|---|
| Signed PDF | `signature_invalidated` warning **before** starting |
| Encrypted PDF | password prompt; explicit failure otherwise |
| Unreachable target | §7.4 |
| Mixed-format multi-select | grouped by kind, one output per input, per-file status in the report |
| Filename collision | `-compressed`, then `-compressed-2`; never overwrite |
| Long paths / UNC / Unicode / emoji | `\\?\` prefix on Windows; `OsString` end-to-end, never `String` for paths |
| EXIF orientation | applied to pixels **before** resize, then stripped |
| ICC profile | preserved; stripped only when byte-identical to sRGB |
| Animated WebP / GIF | detected and refused explicitly (MVP scope) |
| Locked file (Windows) | 3 retries with 150 ms backoff, then report the lock |
| Read-only dir / disk full | pre-flight writability check; temp-then-rename |
| Concurrent invocations | single-instance lock + queue |
| Cancellation | token checked between encodes/pages |
| Custom size input | accepts `500 KB`, `1.5 MB`, `500k`, `1,5 MB`; floor 10 KB |
| Corrupt / zero-byte input | per-file failure only |

---

## 11. Testing

1. **Search unit tests** against a synthetic `Codec` with an analytical optimum —
   property-based over random `(w, h, target, policy)`.
2. **Fixture corpus**, ~30 real files: scanned PDF, text thesis, form with fields,
   screenshot, phone photo, CMYK print PDF, encrypted, signed, animated WebP,
   corrupt, zero-byte, CJK+emoji filename, 300-char path.
3. **Golden outcomes**: each fixture asserts `out_bytes ≤ target`, `reached`,
   text-preservation where applicable, and page/image count invariance.
4. **Cross-platform parity**: the same corpus runs on both CI runners; size
   differences between platforms beyond ±3% are a bug.
5. **Cold-start bench**: 50 launches, p50/p95, recorded per release.

---

## 12. Milestones

| # | Scope | Exit criterion |
|---|---|---|
| **M0** | `bic-core` + `bic` CLI + corpus + search tests | `bic --target 500k` deterministic on every fixture; exit codes and `JobReport` stable |
| **M1** | Slint GUI + progress + cancel + drag-and-drop + trace harness | First frame ≤ 150 ms p50; usable without any shell integration |
| **M2** | Nautilus shim + split PKGBUILD + metainfo | Works on real Arch/GNOME; clean-chroot `makepkg` passes |
| **M3a** | Windows legacy registry menu | Right-click works in "Show more options" on a clean Win11 VM |
| **M3b** | Sparse package + COM + signing + installer | Appears in the Win11 top-level menu; signed install on a clean VM |
| **M4** | Video/audio via FFmpeg | — |

M0 and M3a are the two de-risking milestones: one proves the engine, the other
proves the shell path. Neither depends on the other.

**Scoping:** the implementation plan that follows this spec covers **M0 and M1**
in detail. M2 and M3a/M3b are specified here at contract level and get their own
plans once M0 ships — planning a sparse-package installer before the engine exists
would be planning against guesses.

---

## 13. Open questions

| # | Question | Owner | Blocks |
|---|---|---|---|
| O1 | Shared Slint GUI or a native GTK4 front-end on Linux? | Collaborator | M1 |
| O2 | Product name. "Built-in Compress" reads like an OS feature — a trust asset or a confusion risk? | Both | M3a (menu label is user-visible) |
| O3 | Windows installer: WiX vs Inno Setup vs MSIX-only | Windows | M3b |
| O4 | Does `bic` need a `--dry-run` / `--explain` mode for power users? | Both | M0 (cheap now, awkward later) |

---

## 14. Risks

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Tier 1 PDF rewriting breaks exotic files | medium | high | corpus coverage per filter/colorspace case; never overwrite input; per-file failure isolation |
| D3 makes "impossible" common enough to feel broken | medium | medium | §7.4 UX + feasibility-first; measure unreachable rate on the corpus |
| M3b packaging/signing drags | high | high | M3a ships independently; M3b is the last milestone |
| Policy detector misclassifies | medium | medium | fall back to `document`; visible override in GUI |
| Two owners diverge on the contract | medium | high | `bic-ipc` is frozen and versioned; CI builds both tracks |
