#[cfg(not(target_arch = "wasm32"))]
use mozjpeg::{ColorSpace, Compress};
#[cfg(not(target_arch = "wasm32"))]
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::policy::{Rgb8Image, Subsampling};

/// Encode an RGB8 buffer as a 3-component (YCbCr) JPEG.
///
/// The input colour space is always `JCS_RGB`: mozjpeg converts it internally,
/// so a four-channel CMYK input can never leak into the output as `JCS_CMYK`.
/// Callers must have converted any 4-channel source to RGB (the decoder's
/// `to_rgba8` followed by `flatten_on_white` does this).
#[cfg(not(target_arch = "wasm32"))]
pub fn encode_jpeg(img: &Rgb8Image, q: u8, sub: Subsampling) -> anyhow::Result<Vec<u8>> {
    let expected = (img.w as usize)
        .checked_mul(img.h as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| anyhow::anyhow!("JPEG dimensions overflow: {}x{}", img.w, img.h))?;
    anyhow::ensure!(
        img.data.len() == expected,
        "JPEG needs an RGB buffer of {expected} bytes, got {}",
        img.data.len()
    );
    anyhow::ensure!((1..=100).contains(&q), "JPEG quality {q} is out of range");

    // mozjpeg reports libjpeg errors by unwinding through C code; contain that
    // so a bad encode becomes a normal error rather than aborting the process.
    let attempt = catch_unwind(AssertUnwindSafe(|| -> anyhow::Result<Vec<u8>> {
        let mut comp = Compress::new(ColorSpace::JCS_RGB);
        comp.set_size(img.w as usize, img.h as usize);
        comp.set_quality(f32::from(q));
        match sub {
            Subsampling::Y444 => comp.set_chroma_sampling_pixel_sizes((1, 1), (1, 1)),
            Subsampling::Y420 => comp.set_chroma_sampling_pixel_sizes((2, 2), (2, 2)),
        }
        let mut started = comp
            .start_compress(Vec::new())
            .map_err(|e| anyhow::anyhow!("JPEG setup failed: {e}"))?;
        started
            .write_scanlines(&img.data)
            .map_err(|e| anyhow::anyhow!("JPEG scanline write failed: {e}"))?;
        started
            .finish()
            .map_err(|e| anyhow::anyhow!("JPEG finish failed: {e}"))
    }));

    match attempt {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!("mozjpeg panicked while encoding")),
    }
}

/// mozjpeg-sys is native C and is deliberately not a dependency on wasm32.
/// The pure-Rust callers still see the same signature and get a clean error.
#[cfg(target_arch = "wasm32")]
pub fn encode_jpeg(_img: &Rgb8Image, _q: u8, _sub: Subsampling) -> anyhow::Result<Vec<u8>> {
    anyhow::bail!("JPEG encoding is unavailable on wasm32 (mozjpeg is native C)")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// Locate the SOF marker and return its component count. `None` means no
    /// baseline/progressive SOF was found.
    fn sof_components(jpeg: &[u8]) -> Option<u8> {
        let mut i = 2;
        while i + 9 < jpeg.len() {
            if jpeg[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = jpeg[i + 1];
            if marker == 0xC0 || marker == 0xC2 {
                return Some(jpeg[i + 9]);
            }
            if marker == 0xD9 || marker == 0xDA {
                return None;
            }
            let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
            i += 2 + len.max(2);
        }
        None
    }

    #[test]
    fn always_writes_three_components_from_an_rgb_buffer() {
        let img = Rgb8Image {
            w: 16,
            h: 16,
            data: vec![128; 16 * 16 * 3],
        };
        for sub in [Subsampling::Y444, Subsampling::Y420] {
            let out = encode_jpeg(&img, 75, sub).unwrap();
            assert_eq!(
                sof_components(&out),
                Some(3),
                "SOF must declare 3 components"
            );
        }
    }

    #[test]
    fn rejects_buffers_that_are_not_rgb8() {
        let img = Rgb8Image {
            w: 2,
            h: 2,
            data: vec![0; 2 * 2 * 4],
        };
        assert!(encode_jpeg(&img, 75, Subsampling::Y444).is_err());
    }
}
