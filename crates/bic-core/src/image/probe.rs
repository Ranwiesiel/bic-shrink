use crate::image::decode::{decode, flatten_on_white};
use crate::image::jpeg::encode_jpeg;
use crate::image::resize::resize_rgb;
use crate::image::webp::encode_webp;
use crate::policy::{Rgb8Image, Subsampling};
use crate::probe::{sniff, Kind};
use crate::search::SizeProbe;

/// Decode-once size oracle. Pixels are decoded to RGB8 a single time; the most
/// recent `(q, scale)` encode is memoised so the search can re-read its size
/// without re-encoding, and `take_encoded` hands the winning bytes to the caller.
pub struct ImageProbe {
    pixels: Rgb8Image,
    kind: Kind,
    subsampling: Subsampling,
    last: Option<(u8, f32, Vec<u8>)>,
}

impl ImageProbe {
    pub fn new(bytes: &[u8]) -> anyhow::Result<Self> {
        let kind = sniff(bytes);
        let pixels = flatten_on_white(&decode(bytes)?);
        Ok(Self {
            pixels,
            kind,
            subsampling: Subsampling::Y420,
            last: None,
        })
    }

    /// Build a JPEG-output probe from already-decoded RGB pixels.
    ///
    /// Merge-to-PDF must emit a JPEG for every page even when the input is a
    /// PNG/WebP, which `ImageProbe::new` cannot encode. The pixels are supplied
    /// by the caller so decoding happens exactly once.
    pub fn from_rgb(pixels: Rgb8Image, subsampling: Subsampling) -> Self {
        Self {
            pixels,
            kind: Kind::Jpeg,
            subsampling,
            last: None,
        }
    }

    /// Use the caller's policy subsampling for JPEG probes (Document = Y444,
    /// Photo = Y420). Defaults to Y420. Any cached encode is discarded because
    /// its bytes were produced with the previous setting.
    pub fn with_subsampling(mut self, sub: Subsampling) -> Self {
        self.subsampling = sub;
        self.last = None;
        self
    }

    /// Return the bytes produced by the last `size` call, clearing the cache.
    ///
    /// WebP probes at method 4 for a fast search, but the delivered image is
    /// re-encoded at method 6. The search accepted the method-4 size, so the
    /// final bytes must never be larger: keep the method-6 result only when it
    /// is actually shorter, and fall back to the probed bytes on any failure.
    pub fn take_encoded(&mut self) -> Option<Vec<u8>> {
        let (q, scale, probed) = self.last.take()?;
        if self.kind != Kind::WebP {
            return Some(probed);
        }
        let scaled = resize_rgb(&self.pixels, scale);
        Some(match encode_webp(&scaled, q, 6) {
            Ok(final_bytes) if final_bytes.len() <= probed.len() => final_bytes,
            _ => probed,
        })
    }
}

impl SizeProbe for ImageProbe {
    fn size(&mut self, q: u8, scale: f32) -> anyhow::Result<usize> {
        if let Some((cached_q, cached_scale, bytes)) = &self.last {
            if *cached_q == q && *cached_scale == scale {
                return Ok(bytes.len());
            }
        }

        let scaled = resize_rgb(&self.pixels, scale);
        let bytes = match self.kind {
            Kind::Jpeg => encode_jpeg(&scaled, q, self.subsampling)?,
            // Method 4 is fast enough for the many probes a convergence search
            // performs; take_encoded re-encodes the winner at method 6.
            Kind::WebP => encode_webp(&scaled, q, 4)?,
            other => anyhow::bail!("encoding for {other:?} is not implemented yet"),
        };
        let len = bytes.len();
        self.last = Some((q, scale, bytes));
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use crate::image::decode::{decode, flatten_on_white};
    use crate::image::jpeg::encode_jpeg;
    use crate::policy::Subsampling;
    use crate::search::SizeProbe;

    use super::ImageProbe;

    #[test]
    fn jpeg_flattens_alpha_onto_white() {
        let d = decode(include_bytes!("../../tests/fixtures/rgba.png")).unwrap();
        let rgb = flatten_on_white(&d);
        let out = encode_jpeg(&rgb, 80, Subsampling::Y444).unwrap();
        assert_eq!(&out[0..2], &[0xFF, 0xD8]); // SOI
        assert_eq!(&out[out.len() - 2..], &[0xFF, 0xD9]); // EOI
        let back = decode(&out).unwrap();
        assert_eq!((back.w, back.h), (rgb.w, rgb.h));
        assert_eq!(&back.rgba[0..3], &[255, 255, 255]); // transparent became white
    }

    #[test]
    fn cmyk_jpeg_is_converted_to_rgb_not_misinterpreted() {
        let d = decode(include_bytes!("../../tests/fixtures/cmyk.jpg")).unwrap();
        let rgb = flatten_on_white(&d);
        // Adobe CMYK JPEG, K=64: correct RGB is 255-64 = 191. Neutrality alone
        // would also pass a naive black or white read, so pin the luminance too.
        let (r, g, b) = (rgb.data[0], rgb.data[1], rgb.data[2]);
        assert!(
            r.abs_diff(g) < 12 && g.abs_diff(b) < 12,
            "expected neutral grey, got ({r},{g},{b})"
        );
        for &channel in &[r, g, b] {
            assert!(
                (185..=197).contains(&channel),
                "expected ~191 grey, got ({r},{g},{b})"
            );
        }

        // C=255, M=Y=K=0 must be cyan. A mapping that only inverts K and ignores
        // C/M/Y would still produce grey on the patch above, but fails here.
        let d = decode(include_bytes!("../../tests/fixtures/cmyk_cyan.jpg")).unwrap();
        let rgb = flatten_on_white(&d);
        let (r, g, b) = (rgb.data[0], rgb.data[1], rgb.data[2]);
        assert!(
            r < 12 && (243..=255).contains(&g) && (243..=255).contains(&b),
            "expected cyan (0,255,255), got ({r},{g},{b})"
        );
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
    fn with_subsampling_changes_the_encoded_size() {
        let bytes = include_bytes!("../../tests/fixtures/photo.jpg");
        let mut y420 = ImageProbe::new(bytes).unwrap();
        let mut y444 = ImageProbe::new(bytes)
            .unwrap()
            .with_subsampling(Subsampling::Y444);
        assert_ne!(y420.size(70, 1.0).unwrap(), y444.size(70, 1.0).unwrap());
    }

    #[test]
    fn take_encoded_returns_the_bytes_for_the_last_probe() {
        let mut p = ImageProbe::new(include_bytes!("../../tests/fixtures/photo.jpg")).unwrap();
        let n = p.size(70, 0.5).unwrap();
        let out = p.take_encoded().unwrap();
        assert_eq!(out.len(), n);
        assert!(p.take_encoded().is_none());
    }
}
