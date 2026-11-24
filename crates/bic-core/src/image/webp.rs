#[cfg(not(target_arch = "wasm32"))]
use webp::{Encoder, WebPConfig};

use crate::policy::Rgb8Image;

/// Encode an RGB8 buffer as a *lossy* WebP image.
///
/// `image`'s own WebP encoder is lossless-only, which is why this crate wraps
/// libwebp directly for the lossy search ladder. `method` is libwebp's
/// effort/speed trade-off (0 = fastest, 6 = slowest but smallest; 4 is the
/// library default used while searching). At method 4 this is equivalent to
/// `Encoder::encode(q)`; the advanced path exists so the final encode can ask
/// for method 6 without changing the function signature.
#[cfg(not(target_arch = "wasm32"))]
pub fn encode_webp(rgb: &Rgb8Image, q: u8, method: u8) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(
        rgb.w > 0 && rgb.h > 0,
        "WebP dimensions must be positive: {}x{}",
        rgb.w,
        rgb.h
    );
    let expected = (rgb.w as usize)
        .checked_mul(rgb.h as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| anyhow::anyhow!("WebP dimensions overflow: {}x{}", rgb.w, rgb.h))?;
    anyhow::ensure!(
        rgb.data.len() == expected,
        "WebP needs an RGB buffer of {expected} bytes, got {}",
        rgb.data.len()
    );
    anyhow::ensure!(q <= 100, "WebP quality {q} is out of range");
    anyhow::ensure!(method <= 6, "WebP method {method} is out of range");

    let encoder = Encoder::from_rgb(&rgb.data, rgb.w, rgb.h);
    let mut config =
        WebPConfig::new().map_err(|_| anyhow::anyhow!("WebP configuration init failed"))?;
    config.quality = f32::from(q);
    config.method = i32::from(method);
    let encoded = encoder
        .encode_advanced(&config)
        .map_err(|e| anyhow::anyhow!("WebP encode failed: {e:?}"))?;
    Ok(encoded.to_vec())
}

/// libwebp is native C and is deliberately not a dependency on wasm32. Callers
/// get the same signature and an honest error rather than fabricated bytes.
#[cfg(target_arch = "wasm32")]
pub fn encode_webp(_rgb: &Rgb8Image, _q: u8, _method: u8) -> anyhow::Result<Vec<u8>> {
    anyhow::bail!("WebP encoding is unavailable on wasm32 (libwebp is native C)")
}

#[cfg(test)]
mod tests {
    use crate::image::decode::{decode, flatten_on_white};
    use crate::image::ImageProbe;
    use crate::search::SizeProbe;

    use super::encode_webp;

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

    #[test]
    fn final_webp_bytes_never_exceed_the_probed_size() {
        let d = decode(include_bytes!("../../tests/fixtures/photo.jpg")).unwrap();
        let rgb = flatten_on_white(&d);
        let input = encode_webp(&rgb, 80, 4).unwrap();

        let mut probe = ImageProbe::new(&input).unwrap();
        let probed = probe.size(70, 0.5).unwrap();
        let out = probe.take_encoded().unwrap();

        assert!(!out.is_empty());
        assert!(out.len() <= probed);
        assert_eq!(&out[0..4], b"RIFF");
        assert_eq!(&out[8..12], b"WEBP");
    }
}
