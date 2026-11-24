//! Tier 1: DCTDecode image XObject recompression. Text, vectors and fonts are
//! left byte-for-byte untouched; only the image streams change.

use anyhow::Context as _;
use lopdf::Object;

use crate::image::{decode, encode_jpeg, flatten_on_white, resize_rgb};
use crate::pdf::analyse::PdfAnalysis;
use crate::policy::Subsampling;

/// DPI and JPEG quality used for every DCTDecode image in the document.
#[derive(Debug, Clone, Copy)]
pub struct Tier1Cfg {
    pub target_dpi: f32,
    pub quality: u8,
}

/// Payload-byte totals over the image streams that were rewritten.
#[derive(Debug, Clone, Copy)]
pub struct Tier1Stats {
    pub images_rewritten: u32,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// Recompress DCTDecode image XObjects at `cfg.target_dpi` / `cfg.quality`.
///
/// Only image streams change: page content, text and fonts are never touched.
/// Images with any other filter (FlateDecode, JPXDecode, …) are left alone.
pub fn tier1(
    doc: &mut lopdf::Document,
    analysis: &PdfAnalysis,
    cfg: &Tier1Cfg,
) -> anyhow::Result<Tier1Stats> {
    let mut stats = Tier1Stats {
        images_rewritten: 0,
        bytes_before: 0,
        bytes_after: 0,
    };

    for image in &analysis.images {
        if image.filter != "DCTDecode" {
            continue;
        }
        let id = (image.obj_id.0, image.obj_id.1);

        // DCTDecode stream bytes are a standalone JPEG; `image` decodes them
        // to straight RGBA, which is flattened onto white before re-encoding.
        let decoded = {
            let stream = doc
                .get_object(id)
                .with_context(|| format!("missing image object {id:?}"))?
                .as_stream()
                .with_context(|| format!("object {id:?} is not a stream"))?;
            decode(&stream.content).with_context(|| format!("decoding DCT image {id:?}"))?
        };
        let rgb = flatten_on_white(&decoded);

        // Downsample only: an image already below the target DPI is re-encoded
        // at its native resolution. `analyse` always sets a positive fallback
        // DPI, so the zero case is purely defensive.
        let scale = if image.effective_dpi > 0.0 {
            (cfg.target_dpi / image.effective_dpi).min(1.0)
        } else {
            1.0
        };
        let resized = resize_rgb(&rgb, scale);
        // PDFs are Document policy: 4:4:4 chroma preserves text-like edges.
        let encoded = encode_jpeg(&resized, cfg.quality, Subsampling::Y444)
            .with_context(|| format!("encoding DCT image {id:?}"))?;

        let stream = doc
            .get_object_mut(id)
            .with_context(|| format!("missing image object {id:?}"))?
            .as_stream_mut()
            .with_context(|| format!("object {id:?} is not a stream"))?;
        stats.bytes_before = stats
            .bytes_before
            .saturating_add(stream.content.len() as u64);
        stream.content = encoded;
        stats.bytes_after = stats
            .bytes_after
            .saturating_add(stream.content.len() as u64);

        stream
            .dict
            .set(b"Width", Object::Integer(i64::from(resized.w)));
        stream
            .dict
            .set(b"Height", Object::Integer(i64::from(resized.h)));
        stream
            .dict
            .set(b"Filter", Object::Name(b"DCTDecode".to_vec()));
        stream
            .dict
            .set(b"ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        stream.dict.set(b"BitsPerComponent", Object::Integer(8));
        // Predictor/colour decode parameters belong to Flate streams; leaving
        // them on a DCTDecode stream would corrupt the decoded image.
        let _ = stream.dict.remove(b"DecodeParms");

        stats.images_rewritten += 1;
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::analyse::analyse;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    /// Count real `/Page` objects, ignoring `/Pages` tree nodes.
    fn pdf_page_count(bytes: &[u8]) -> u32 {
        lopdf::Document::load_mem(bytes).unwrap().get_pages().len() as u32
    }

    #[test]
    fn rewrites_dct_images_and_preserves_page_count() {
        let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let a = analyse(&doc);
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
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
        // The fixture's 850px images are placed at 100 dpi; 72 dpi gives
        // scale 0.72, so this genuinely exercises the downsampling path.
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 72.0,
                quality: 75,
            },
        )
        .unwrap();
        let img = doc.get_object(orig.obj_id).unwrap().as_stream().unwrap();
        let w: i64 = img.dict.get(b"Width").unwrap().as_i64().unwrap();
        assert!(w < orig.width as i64);
        assert!(img.dict.get(b"Filter").unwrap().as_name().unwrap() == b"DCTDecode");
    }

    #[test]
    fn never_upscales_when_target_dpi_exceeds_effective_dpi() {
        let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let a = analyse(&doc);
        let orig = a.images[0].clone();
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
        assert_eq!(stats.images_rewritten as usize, a.images.len());
        let img = doc.get_object(orig.obj_id).unwrap().as_stream().unwrap();
        let w: i64 = img.dict.get(b"Width").unwrap().as_i64().unwrap();
        assert_eq!(w, orig.width as i64, "a 100 dpi image must not be upscaled");
    }
}
