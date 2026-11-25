pub mod analyse;
pub mod merge;
pub mod tier0;
pub mod tier1;
pub mod tier2;

pub use analyse::{ImageXObject, PdfAnalysis};

use anyhow::Context as _;
use lopdf::Document;

use crate::exec::{CancelToken, Cancelled};
use crate::policy::Policy;
use crate::report::Params;
use crate::search::SearchError;

use self::analyse::analyse;
use self::tier0::tier0;
use self::tier1::{tier1, Tier1Cfg};
use self::tier2::{gs_available, tier2, validate_gs_output};

/// The bytes and the reported parameters of a successful PDF search.
#[derive(Debug, Clone)]
pub struct PdfOutcome {
    pub bytes: Vec<u8>,
    pub params: Params,
}

/// Number of downward DPI probes and upward quality nudges after tier 0.
const MAX_BISECTION_PROBES: usize = 4;
const MAX_UPWARD_NUDGES: usize = 2;
/// Conservative resolution for the optional Ghostscript attempt when image
/// analysis yields no usable DPI (e.g. a vector-only PDF).
const TIER2_DEFAULT_DPI: u32 = 150;

/// lopdf 0.37 only emits object streams through `save_with_options`, so the
/// final save (not tier 0 itself) opts in here. Level 6 actually compresses the
/// stream; the builder's default of 0 would only wrap it in an empty filter.
fn save_pdf(doc: &mut Document) -> anyhow::Result<Vec<u8>> {
    let options = lopdf::SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(6)
        .build();
    let mut out = Vec::new();
    doc.save_with_options(&mut out, options)
        .context("serialising PDF")?;
    Ok(out)
}

/// Final attempt when tiers 0/1 cannot reach the target. Ghostscript is an
/// optional accelerator (decision D2): if it is absent, cancelled, fails or
/// produces something still too large, the caller's original `Infeasible` is
/// preserved verbatim so the engine behaves exactly as it did before tier 2.
fn tier2_last_resort(
    bytes: &[u8],
    target: u64,
    min_achievable: usize,
    dpi: u32,
    quality: u8,
    cancel: &CancelToken,
    analysis: &PdfAnalysis,
) -> Result<PdfOutcome, SearchError> {
    let infeasible = || SearchError::Infeasible { min_achievable };
    // Cancellation is not infeasibility: carry the sentinel so exec.rs can
    // report Status::Skipped. A missing Ghostscript is still Infeasible.
    if cancel.is_cancelled() {
        return Err(SearchError::Probe(Cancelled.into()));
    }
    if gs_available().is_none() {
        return Err(infeasible());
    }
    let out = match tier2(bytes, dpi, quality) {
        Ok(out) if out.len() as u64 <= target => out,
        _ => return Err(infeasible()),
    };
    // A corrupt or page-losing gs output must never reach exec.rs. Per D2 a
    // failing optional accelerator is silent: keep the original Infeasible.
    if validate_gs_output(&out, analysis.page_count).is_err() {
        return Err(infeasible());
    }
    Ok(PdfOutcome {
        bytes: out,
        params: Params {
            tier: Some(2),
            quality: Some(quality),
            dpi: Some(dpi),
            ..Params::default()
        },
    })
}

/// Tier 0 → tier 1 with a bounded DPI search. No tier ever rasterises a page;
/// if even the policy's resolution floor cannot fit, search reports
/// `Infeasible` with the size measured at the smallest DPI tried.
pub fn compress_pdf(
    bytes: &[u8],
    target: u64,
    policy: &Policy,
    cancel: &CancelToken,
) -> Result<PdfOutcome, SearchError> {
    let mut doc = Document::load_mem(bytes)
        .map_err(|e| SearchError::Probe(anyhow::anyhow!("PDF parse failed: {e}")))?;
    let preliminary = analyse(&doc);
    if preliminary.encrypted {
        // Ghostscript and the tiers alike cannot read encrypted input without a
        // password. Fail explicitly instead of saving a document we cannot see.
        return Err(SearchError::Probe(anyhow::anyhow!(
            "encrypted PDF requires a password"
        )));
    }

    tier0(&mut doc).map_err(SearchError::Probe)?;
    let analysis = analyse(&doc);
    // The writer mutates version/max_id, so never save the baseline itself.
    let baseline = save_pdf(&mut doc.clone()).map_err(SearchError::Probe)?;
    if baseline.len() as u64 <= target {
        return Ok(PdfOutcome {
            bytes: baseline,
            params: Params {
                tier: Some(0),
                ..Params::default()
            },
        });
    }
    if cancel.is_cancelled() {
        return Err(SearchError::Probe(Cancelled.into()));
    }
    if analysis.images.is_empty() || analysis.image_bytes == 0 {
        return tier2_last_resort(
            bytes,
            target,
            baseline.len(),
            TIER2_DEFAULT_DPI,
            policy.q_floor,
            cancel,
            &analysis,
        );
    }

    let max_dpi = analysis
        .images
        .iter()
        .map(|image| image.effective_dpi)
        .fold(0.0f32, f32::max);
    let min_dpi = analysis
        .images
        .iter()
        // Inline images carry their own CTM-based DPI and are rewritten into
        // bounded-size XObjects by tier 1; a small logo must never steer the
        // global DPI search and downscale real scans (final review finding 2).
        .filter(|image| image.inline.is_none())
        .map(|image| image.effective_dpi)
        .filter(|dpi| *dpi > 0.0 && dpi.is_finite())
        .fold(f32::MAX, f32::min);
    if !min_dpi.is_finite() || min_dpi <= 0.0 {
        return tier2_last_resort(
            bytes,
            target,
            baseline.len(),
            TIER2_DEFAULT_DPI,
            policy.q_floor,
            cancel,
            &analysis,
        );
    }
    // The policy's resolution floor is a fraction of native effective DPI.
    let floor_dpi = min_dpi * policy.s_floor.max(0.01);
    // projected = image_bytes·(dpi/effective_dpi)² + non_image_bytes. Use the
    // lowest effective DPI so the projection never underestimates the bytes.
    let projected_scale = ((target.saturating_sub(analysis.non_image_bytes).max(1) as f64)
        / analysis.image_bytes.max(1) as f64)
        .sqrt() as f32;
    let starting_dpi = (min_dpi * projected_scale).clamp(floor_dpi, max_dpi);

    // Tier 1 rewrites image streams in place, so every DPI probe starts from a
    // fresh clone of the tier-0 baseline.
    let probe = |dpi: f32| -> Result<(usize, Vec<u8>), SearchError> {
        if cancel.is_cancelled() {
            return Err(SearchError::Probe(Cancelled.into()));
        }
        let mut trial = doc.clone();
        tier1(
            &mut trial,
            &analysis,
            &Tier1Cfg {
                target_dpi: dpi,
                quality: policy.q_floor,
            },
            cancel,
        )
        // anyhow's downcast walks context layers, so the Cancelled sentinel
        // from tier 1 is still visible to exec.rs through this wrapper.
        .map_err(|e| SearchError::Probe(e.context(format!("tier 1 at {dpi} dpi"))))?;
        let encoded = save_pdf(&mut trial).map_err(SearchError::Probe)?;
        Ok((encoded.len(), encoded))
    };

    let (first_len, first_bytes) = probe(starting_dpi)?;
    let mut smallest = (starting_dpi, first_len);
    let mut best = if first_len as u64 <= target {
        Some((starting_dpi, first_bytes))
    } else {
        None
    };

    if best.is_none() && starting_dpi > floor_dpi {
        let (mut lo, mut hi) = (floor_dpi, starting_dpi); // hi does not fit
        for _ in 0..MAX_BISECTION_PROBES {
            let mid = (lo as f64 * hi as f64).sqrt() as f32;
            if mid <= lo || mid >= hi {
                break;
            }
            let (len, bytes) = probe(mid)?;
            if mid < smallest.0 {
                smallest = (mid, len);
            }
            if len as u64 <= target {
                best = Some((mid, bytes));
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }

    let Some((mut dpi, mut bytes)) = best else {
        // The cheapest point the pure-Rust search is allowed to try is the
        // policy resolution floor; offer that to Ghostscript as a last resort.
        let floor = floor_dpi.round().max(1.0) as u32;
        return tier2_last_resort(
            bytes,
            target,
            smallest.1,
            floor,
            policy.q_floor,
            cancel,
            &analysis,
        );
    };
    // Spend leftover budget on the only remaining quality lever: a higher DPI,
    // capped at native resolution (tier 1 never upscales).
    for _ in 0..MAX_UPWARD_NUDGES {
        let next = (dpi * 1.15).min(max_dpi);
        if next <= dpi {
            break;
        }
        let (candidate_len, candidate_bytes) = probe(next)?;
        if candidate_len as u64 <= target {
            dpi = next;
            bytes = candidate_bytes;
        } else {
            break;
        }
    }
    Ok(PdfOutcome {
        bytes,
        params: Params {
            tier: Some(1),
            quality: Some(policy.q_floor),
            dpi: Some(dpi.round() as u32),
            scale: Some((dpi / min_dpi).min(1.0)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::CancelToken;
    use crate::policy::{policy_for, Class};
    use crate::search::SearchError;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// Real page-tree count, not a raw `/Page` token scan.
    fn pdf_page_count(bytes: &[u8]) -> u32 {
        lopdf::Document::load_mem(bytes).unwrap().get_pages().len() as u32
    }

    fn extracted_text(doc: &lopdf::Document) -> Vec<u8> {
        let mut out = Vec::new();
        for page_id in doc.page_iter() {
            let Ok(bytes) = doc.get_page_content(page_id) else {
                continue;
            };
            let Ok(content) = lopdf::content::Content::decode(&bytes) else {
                continue;
            };
            for op in &content.operations {
                match op.operator.as_str() {
                    "Tj" => {
                        if let Some(s) = op.operands.first().and_then(|o| o.as_str().ok()) {
                            out.extend_from_slice(s);
                        }
                    }
                    "TJ" => {
                        if let Some(arr) = op.operands.first().and_then(|o| o.as_array().ok()) {
                            for item in arr {
                                if let Ok(s) = item.as_str() {
                                    out.extend_from_slice(s);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }

    #[test]
    fn hits_the_target_on_a_scanned_pdf_without_losing_pages() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        let out = compress_pdf(
            &src,
            500_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap();
        assert!(out.bytes.len() <= 500_000);
        assert_eq!(pdf_page_count(&out.bytes), 12);
        assert_eq!(out.params.tier, Some(1));
    }

    #[test]
    fn tier0_alone_is_used_when_it_already_fits() {
        let src = std::fs::read(fixture("thesis.pdf")).unwrap();
        let target = src.len() as u64;
        let out = compress_pdf(
            &src,
            target,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap();
        assert_eq!(out.params.tier, Some(0));
    }

    #[test]
    fn reports_unreachable_instead_of_overrunning() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        match compress_pdf(
            &src,
            20_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        ) {
            Err(SearchError::Infeasible { min_achievable }) => {
                assert!(min_achievable > 20_000);
            }
            other => panic!("expected Infeasible, got {other:?}"),
        }
    }

    #[test]
    fn encrypted_input_fails_explicitly_without_a_password() {
        let src = std::fs::read(fixture("encrypted.pdf")).unwrap();
        let err = compress_pdf(
            &src,
            10_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap_err();
        let SearchError::Probe(err) = err else {
            panic!("expected an explicit probe error, got {err:?}");
        };
        let msg = format!("{err:#}").to_lowercase();
        assert!(
            msg.contains("encrypted") || msg.contains("password"),
            "unexpected error: {msg}"
        );
    }

    /// lopdf 0.37 only emits object streams at save time; the final save must
    /// opt in explicitly (Task 16 deferral).
    #[test]
    fn final_save_emits_object_streams() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        let out = compress_pdf(
            &src,
            500_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap();
        assert!(
            out.bytes.windows(7).any(|w| w == b"/ObjStm"),
            "final save did not emit an object stream"
        );
        assert_eq!(pdf_page_count(&out.bytes), 12);
    }

    /// Task 17 review: decoded text and page count must be invariant through
    /// tier 1 *and* the final object-stream save/reload.
    #[test]
    fn text_and_pages_survive_the_full_search_and_save() {
        let src = std::fs::read(fixture("thesis.pdf")).unwrap();
        let text_before = extracted_text(&lopdf::Document::load_mem(&src).unwrap());
        assert!(!text_before.is_empty(), "fixture has no text");
        let out = compress_pdf(
            &src,
            9_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap();
        assert!(out.bytes.len() <= 9_000);
        assert_eq!(out.params.tier, Some(1));
        let reloaded = lopdf::Document::load_mem(&out.bytes).unwrap();
        assert_eq!(reloaded.get_pages().len(), 2);
        assert_eq!(extracted_text(&reloaded), text_before);
        assert!(analyse(&reloaded).has_text);
    }

    /// Final review finding 2: a small inline image must be measured from its
    /// placement CTM, not the `width / 8.5` fallback, or its bogus ~23 dpi
    /// drags the global search down and destroys the real scans.
    #[test]
    fn inline_logo_does_not_downscale_the_scans() {
        let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let page_id = doc.page_iter().next().unwrap();
        let content_id = doc
            .get_object(page_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_reference()
            .unwrap();
        // A 200x100 grey logo placed in a 1-inch box: its real DPI is 200,
        // while the old fallback would report 200 / 8.5 = 23.5.
        let mut inline =
            b"q 72 0 0 72 0 0 cm\nBI /W 200 /H 100 /BPC 8 /CS /DeviceGray\nID\n".to_vec();
        inline.extend(std::iter::repeat(b'\x80').take(200 * 100));
        inline.extend_from_slice(b"\nEI\nQ\n");
        let stream = doc
            .get_object_mut(content_id)
            .unwrap()
            .as_stream_mut()
            .unwrap();
        inline.extend_from_slice(&stream.content);
        stream.content = inline;
        stream.dict.set(
            b"Length",
            lopdf::Object::Integer(stream.content.len() as i64),
        );
        let src = save_pdf(&mut doc.clone()).unwrap();

        let before = analyse(&lopdf::Document::load_mem(&src).unwrap());
        let logo = before.images.iter().find(|i| i.inline.is_some()).unwrap();
        assert!(
            (logo.effective_dpi - 200.0).abs() < 1.0,
            "inline DPI must come from the CTM, got {}",
            logo.effective_dpi
        );
        let scans: Vec<_> = before
            .images
            .iter()
            .filter(|i| i.inline.is_none())
            .collect();
        assert_eq!(scans.len(), 12);
        assert!(scans.iter().all(|i| i.effective_dpi > 90.0));

        let out = compress_pdf(
            &src,
            500_000,
            &policy_for(Class::Document),
            &CancelToken::new(),
        )
        .unwrap();
        assert!(out.bytes.len() <= 500_000);
        assert_eq!(out.params.tier, Some(1));
        // The reported DPI *is* the retained image DPI. With the bogus ~23 dpi
        // inline fallback this search bottoms out near 12 dpi / 0.12 scale.
        let retained_dpi = out.params.dpi.unwrap();
        assert!(
            retained_dpi >= 60,
            "scans were crushed to {retained_dpi} dpi"
        );
        assert!(out.params.scale.unwrap() >= 0.6);

        // Measure the pixels directly. The final object-stream save cannot be
        // re-inventoried by lopdf, so re-run tier 1 in memory at the chosen DPI.
        let mut trial = lopdf::Document::load_mem(&src).unwrap();
        tier0(&mut trial).unwrap();
        let analysis = analyse(&trial);
        tier1(
            &mut trial,
            &analysis,
            &Tier1Cfg {
                target_dpi: retained_dpi as f32,
                quality: out.params.quality.unwrap(),
            },
            &CancelToken::new(),
        )
        .unwrap();
        let after = analyse(&trial);
        let scan_widths: Vec<u32> = after
            .images
            .iter()
            .filter(|i| i.inline.is_none() && i.width >= 300)
            .map(|i| i.width)
            .collect();
        assert_eq!(scan_widths.len(), 12, "unexpected images: {scan_widths:?}");
        assert!(
            scan_widths.iter().all(|&w| w >= 400),
            "scans were downscaled by the inline logo: {scan_widths:?}"
        );
    }

    #[test]
    fn cancellation_between_tiers_stops_the_search() {
        let src = std::fs::read(fixture("scanned.pdf")).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        let err = compress_pdf(&src, 500_000, &policy_for(Class::Document), &cancel).unwrap_err();
        // The tier-boundary checkpoint must carry the sentinel, not a plain
        // error, so exec.rs maps it to Status::Skipped.
        let SearchError::Probe(e) = err else {
            panic!("expected a probe error carrying Cancelled, got {err:?}");
        };
        assert!(e.downcast_ref::<Cancelled>().is_some(), "got {e:#}");
    }
}
