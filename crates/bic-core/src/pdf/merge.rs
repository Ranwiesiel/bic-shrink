//! Explicit merge-to-PDF mode: many images, one target-size PDF, one page each.
//!
//! This mode deliberately converts every input to a JPEG page; D3's "no format
//! conversion" rule governs the compress path, not this user-initiated one.

use anyhow::Context as _;
use lopdf::{Dictionary, Document, Object, Stream};

use crate::image::{decode, flatten_on_white, resize_rgb, ImageProbe};
use crate::policy::{policy_for, policy_lower, Class, Policy};
use crate::report::Params;
use crate::search::{converge, SearchCfg, SearchError, SizeProbe};

/// One converged page, ready to be written into the PDF.
struct PageImage {
    jpeg: Vec<u8>,
    w: u32,
    h: u32,
    params: Params,
}

/// Merge result plus the per-page search parameters. `run_merge` reports the
/// first page's parameters; tests use the full list to prove which policy tier
/// produced the pages.
pub(crate) struct MergeOutcome {
    pub(crate) bytes: Vec<u8>,
    pub(crate) params: Vec<Params>,
}

fn search_cfg(policy: &Policy) -> SearchCfg {
    SearchCfg {
        q_lo: policy.q_floor,
        q_max: policy.q_max,
        s_lo: policy.s_floor,
        headroom_frac: 0.02,
        headroom_min: 2048,
    }
}

/// Decode once per image and converge to the shared per-page budget.
///
/// The probe is built from the already-decoded RGB pixels (`ImageProbe::from_rgb`)
/// rather than the input bytes: `ImageProbe` only encodes JPEG/WebP sources, but
/// every page of a merge must be a JPEG regardless of the input format.
fn search_pages(
    images: &[Vec<u8>],
    per_image_target: u64,
    policy: &Policy,
) -> Result<Vec<PageImage>, SearchError> {
    let mut pages = Vec::with_capacity(images.len());
    for bytes in images {
        let decoded = decode(bytes)
            .map_err(|err| SearchError::Probe(err.context("decoding image for merge")))?;
        let rgb = flatten_on_white(&decoded);
        let mut probe = ImageProbe::from_rgb(rgb.clone(), policy.subsampling);
        let cfg = search_cfg(policy);
        // Clamp instead of wrapping when the target exceeds usize on 32-bit
        // (notably the wasm purity target).
        let budget = per_image_target.min(usize::MAX as u64) as usize;
        let outcome = converge(&mut probe, budget, &cfg)?;
        // `converge` can end on a rejected probe during bisection; re-probe the
        // accepted pair so `take_encoded` yields the certified bytes (same
        // invariant exec.rs maintains for the compress path).
        let accepted = probe
            .size(outcome.q, outcome.scale)
            .map_err(SearchError::Probe)?;
        debug_assert_eq!(accepted, outcome.bytes);
        let jpeg = probe.take_encoded().ok_or_else(|| {
            SearchError::Probe(anyhow::anyhow!("merge encoder produced no bytes"))
        })?;
        // Reuse the exact resize the probe used so the MediaBox matches the
        // embedded JPEG's pixel dimensions.
        let scaled = resize_rgb(&rgb, outcome.scale);
        pages.push(PageImage {
            jpeg,
            w: scaled.w,
            h: scaled.h,
            params: Params {
                quality: Some(outcome.q),
                scale: Some(outcome.scale),
                ..Params::default()
            },
        });
    }
    Ok(pages)
}

/// Build a PDF with one page per image. `MediaBox` follows the brief's
/// 96 px/in → 72 pt/in mapping, so a page is the image's pixel size at 72 DPI.
fn build_pdf(pages: &[PageImage]) -> anyhow::Result<Vec<u8>> {
    let mut doc = Document::new();
    // Reserve the /Pages id first so every /Page can point at its parent.
    let pages_id = doc.add_object(Dictionary::new());
    let mut page_ids = Vec::with_capacity(pages.len());

    for (index, page) in pages.iter().enumerate() {
        let mut image_dict = Dictionary::new();
        image_dict.set(b"Type", Object::Name(b"XObject".to_vec()));
        image_dict.set(b"Subtype", Object::Name(b"Image".to_vec()));
        image_dict.set(b"Width", Object::Integer(i64::from(page.w)));
        image_dict.set(b"Height", Object::Integer(i64::from(page.h)));
        image_dict.set(b"ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        image_dict.set(b"BitsPerComponent", Object::Integer(8));
        image_dict.set(b"Filter", Object::Name(b"DCTDecode".to_vec()));
        let image_id = doc.add_object(Stream::new(image_dict, page.jpeg.clone()));

        // PDF images paint into the unit square; scale that square to the page.
        let w_pt = f64::from(page.w) * 72.0 / 96.0;
        let h_pt = f64::from(page.h) * 72.0 / 96.0;
        let content = format!("q\n{w_pt} 0 0 {h_pt} 0 0 cm\n/Im{index} Do\nQ\n").into_bytes();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content));

        let mut xobjects = Dictionary::new();
        xobjects.set(format!("Im{index}").as_bytes(), Object::Reference(image_id));
        let mut resources = Dictionary::new();
        resources.set(b"XObject", xobjects);

        let mut page_dict = Dictionary::new();
        page_dict.set(b"Type", Object::Name(b"Page".to_vec()));
        page_dict.set(b"Parent", Object::Reference(pages_id));
        page_dict.set(
            b"MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(w_pt as f32),
                Object::Real(h_pt as f32),
            ]),
        );
        page_dict.set(b"Resources", resources);
        page_dict.set(b"Contents", Object::Reference(content_id));
        page_ids.push(doc.add_object(page_dict));
    }

    let kids: Vec<Object> = page_ids.iter().map(|id| Object::Reference(*id)).collect();
    {
        let dict = doc
            .get_object_mut(pages_id)
            .context("missing /Pages node")?
            .as_dict_mut()
            .context("/Pages node is not a dictionary")?;
        dict.set(b"Type", Object::Name(b"Pages".to_vec()));
        dict.set(b"Kids", Object::Array(kids));
        dict.set(b"Count", Object::Integer(page_ids.len() as i64));
    }

    let mut catalog_dict = Dictionary::new();
    catalog_dict.set(b"Type", Object::Name(b"Catalog".to_vec()));
    catalog_dict.set(b"Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog_dict);
    doc.trailer.set(b"Root", Object::Reference(catalog_id));

    let options = lopdf::SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(6)
        .build();
    let mut out = Vec::new();
    doc.save_with_options(&mut out, options)
        .context("serialising merged PDF")?;
    Ok(out)
}

/// One full attempt at the shared target: converge every page at its policy,
/// then assemble and verify the PDF as a whole.
fn attempt(
    images: &[Vec<u8>],
    target: u64,
    policy: &Policy,
) -> Result<(Vec<u8>, Vec<Params>), SearchError> {
    let per_image = target / images.len() as u64;
    let pages = search_pages(images, per_image, policy)?;
    let params = pages.iter().map(|page| page.params.clone()).collect();
    let bytes = build_pdf(&pages).map_err(SearchError::Probe)?;
    if bytes.len() as u64 > target {
        return Err(SearchError::Infeasible {
            min_achievable: bytes.len(),
        });
    }
    Ok((bytes, params))
}

pub(crate) fn merge_images_to_pdf_outcome(
    images: &[Vec<u8>],
    target: u64,
    class: Class,
) -> Result<MergeOutcome, SearchError> {
    if images.is_empty() {
        return Err(SearchError::Probe(anyhow::anyhow!("no images to merge")));
    }
    let (bytes, params) = match attempt(images, target, &policy_for(class)) {
        Ok(result) => result,
        Err(SearchError::Infeasible { .. }) => {
            // The target is shared: when one page cannot reach its floor, every
            // page's floor must give way together, so re-run the whole set once
            // with the lower policy before reporting failure.
            attempt(images, target, &policy_lower(class))?
        }
        Err(err) => return Err(err),
    };
    Ok(MergeOutcome { bytes, params })
}

pub fn merge_images_to_pdf(
    images: &[Vec<u8>],
    target: u64,
    class: Class,
) -> Result<Vec<u8>, SearchError> {
    merge_images_to_pdf_outcome(images, target, class).map(|outcome| outcome.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn pdf_page_count(bytes: &[u8]) -> u32 {
        lopdf::Document::load_mem(bytes).unwrap().get_pages().len() as u32
    }

    #[test]
    fn merges_three_images_into_three_pages_under_target() {
        let imgs: Vec<Vec<u8>> = ["photo.jpg", "screenshot.png", "tiny.png"]
            .iter()
            .map(|f| std::fs::read(fixture(f)).unwrap())
            .collect();
        let out = merge_images_to_pdf(&imgs, 900_000, Class::Document).unwrap();
        assert_eq!(pdf_page_count(&out), 3);
        assert!(out.len() <= 900_000);
    }

    #[test]
    fn merge_reports_unreachable_for_an_impossible_target() {
        // 8,000 B / 4 images = 2,000 B per image, which is below `converge`'s
        // 2 KiB headroom floor. Its budget therefore saturates to 0 for every
        // image, so even policy_lower cannot fit a single page.
        let imgs = vec![std::fs::read(fixture("photo.jpg")).unwrap(); 4];
        assert!(matches!(
            merge_images_to_pdf(&imgs, 8_000, Class::Document),
            Err(SearchError::Infeasible { .. })
        ));
    }

    #[test]
    fn merge_retries_the_whole_set_with_the_lower_policy() {
        // 16,000 B / 4 = 4,000 B per image; `converge` reserves 2,048 B, leaving
        // 1,952 B. Measured with this crate's encoder on photo.jpg (384×384,
        // Y444): the Document floor (q=70, s=0.5) is 3,283 B — infeasible —
        // while the lower floor (q=25, s=0.15) is 560 B — feasible. Only the
        // whole-set policy_lower retry can make this target succeed.
        let imgs = vec![std::fs::read(fixture("photo.jpg")).unwrap(); 4];
        let outcome = merge_images_to_pdf_outcome(&imgs, 16_000, Class::Document).unwrap();
        assert_eq!(pdf_page_count(&outcome.bytes), 4);
        assert!(outcome.bytes.len() <= 16_000);
        assert_eq!(outcome.params.len(), 4);
        assert!(
            outcome
                .params
                .iter()
                .all(|p| p.quality.unwrap_or(100) < 70 || p.scale.unwrap_or(1.0) < 0.5),
            "expected lower-policy params, got {:?}",
            outcome.params
        );
    }
}
