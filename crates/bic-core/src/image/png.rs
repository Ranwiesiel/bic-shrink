//! Discrete PNG rung ladder (spec §6.3). PNG input always produces PNG output:
//! palette rungs write indexed PNG, scale rungs downscale RGBA pixels, and the
//! lossless rung only recompresses the pixel bytes.

use ::image::codecs::png::PngEncoder;
use ::image::imageops::{resize, FilterType};
use ::image::{ExtendedColorType, ImageEncoder, RgbaImage};

use crate::image::decode::{flatten_on_white, Decoded};
use crate::policy::{is_graphic_like, policy_for, Class};

/// One rung of the PNG search. `max_colors: None` is a lossless re-encode;
/// `Some(n)` is an indexed palette of at most `n` colours. `scale` is applied
/// before either encoding step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PngRung {
    pub max_colors: Option<u16>,
    pub scale: f32,
}

const SCALES: [f32; 5] = [1.0, 0.85, 0.7, 0.55, 0.4];
const PALETTE_COUNTS: [u16; 5] = [256, 128, 64, 32, 16];

/// Document: lossless then the five palette rungs at every scale.
/// Photo: lossless only — a photograph is never quantised (spec §6.3).
pub fn ladder(class: Class) -> Vec<PngRung> {
    // The class's quality floor is itself a rung, so a search honouring that
    // floor always has a representable point to land on. The legacy 0.4 rung
    // stays in the ladder (it is useful for later, lower-floor tiers), but the
    // job runner's adapter never selects it for Document.
    let mut scales = SCALES.to_vec();
    let floor = policy_for(class).s_floor;
    if !scales.iter().any(|&s| (s - floor).abs() < 1e-6) {
        let pos = scales
            .iter()
            .position(|&s| s < floor)
            .unwrap_or(scales.len());
        scales.insert(pos, floor);
    }

    let mut rungs = Vec::with_capacity(if class == Class::Document {
        scales.len() * (PALETTE_COUNTS.len() + 1)
    } else {
        scales.len()
    });
    for &scale in &scales {
        rungs.push(PngRung {
            max_colors: None,
            scale,
        });
        if class == Class::Document {
            for &max_colors in &PALETTE_COUNTS {
                rungs.push(PngRung {
                    max_colors: Some(max_colors),
                    scale,
                });
            }
        }
    }
    rungs
}

/// Encode upright RGBA pixels at the requested rung.
///
/// A palette rung first checks the shared graphic-likeness predicate and
/// refuses to quantise photographic content. The gate is applied to the
/// post-resize pixels so a downscaled screenshot remains quantisable.
pub fn encode_png(rgba: &[u8], w: u32, h: u32, rung: &PngRung) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(w > 0 && h > 0, "PNG dimensions must be positive: {w}x{h}");
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| anyhow::anyhow!("PNG dimensions overflow: {w}x{h}"))?;
    anyhow::ensure!(
        rgba.len() == expected,
        "PNG needs an RGBA buffer of {expected} bytes, got {}",
        rgba.len()
    );

    let source = RgbaImage::from_raw(w, h, rgba.to_vec())
        .ok_or_else(|| anyhow::anyhow!("could not build RGBA image {w}x{h}"))?;
    let image = downscale(source, rung.scale);
    let (w, h) = image.dimensions();

    let encoded = match rung.max_colors {
        None => {
            let mut bytes = Vec::new();
            PngEncoder::new(&mut bytes).write_image(
                image.as_raw(),
                w,
                h,
                ExtendedColorType::Rgba8,
            )?;
            bytes
        }
        Some(max_colors) => {
            ensure_graphic_like(&image)?;
            encode_indexed(&image, max_colors)?
        }
    };
    optimize_png(&encoded)
}

/// Lanczos3 keeps text edges legible when a screenshot is downscaled. The
/// `image` crate resizes RGBA directly so alpha survives the rung.
fn downscale(image: RgbaImage, scale: f32) -> RgbaImage {
    if scale == 1.0 {
        return image;
    }
    let (w, h) = image.dimensions();
    let new_w = ((w as f32 * scale).round() as u32).max(1);
    let new_h = ((h as f32 * scale).round() as u32).max(1);
    resize(&image, new_w, new_h, FilterType::Lanczos3)
}

fn ensure_graphic_like(image: &RgbaImage) -> anyhow::Result<()> {
    let (w, h) = image.dimensions();
    let flat = flatten_on_white(&Decoded {
        w,
        h,
        rgba: image.as_raw().to_vec(),
        had_alpha: false,
        icc: None,
    });
    anyhow::ensure!(
        is_graphic_like(&flat),
        "refusing to quantise a photo-like PNG"
    );
    Ok(())
}

/// `image`'s PNG encoder has no palette-write API, so the indexed chunk layout
/// (PLTE + tRNS + 8-bit indices) is written with the `png` crate. Full
/// dithering keeps gradients smooth; the gate restricts this path to flat
/// artwork, where the indexed result still compresses better than RGBA.
fn encode_indexed(image: &RgbaImage, max_colors: u16) -> anyhow::Result<Vec<u8>> {
    let (w, h) = image.dimensions();
    let pixels: Vec<imagequant::RGBA> = image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| imagequant::RGBA {
            r: p[0],
            g: p[1],
            b: p[2],
            a: p[3],
        })
        .collect();

    let mut attributes = imagequant::new();
    attributes.set_max_colors(u32::from(max_colors))?;
    let mut quantizable = attributes.new_image_borrowed(&pixels, w as usize, h as usize, 0.0)?;
    let mut result = attributes.quantize(&mut quantizable)?;
    result.set_dithering_level(1.0)?;
    let (palette, indices) = result.remapped(&mut quantizable)?;
    anyhow::ensure!(!palette.is_empty(), "imagequant returned an empty palette");

    let mut plte = Vec::with_capacity(palette.len() * 3);
    let mut trns = Vec::with_capacity(palette.len());
    for colour in &palette {
        plte.extend_from_slice(&[colour.r, colour.g, colour.b]);
        trns.push(colour.a);
    }

    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w, h);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(plte);
    encoder.set_trns(trns);
    encoder.write_header()?.write_image_data(&indices)?;
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn optimize_png(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut options = oxipng::Options::from_preset(2);
    options.interlace = Some(oxipng::Interlacing::None);
    oxipng::optimize_from_memory(bytes, &options)
        .map_err(|e| anyhow::anyhow!("oxipng optimisation failed: {e}"))
}

/// oxipng depends on libdeflate-sys (native C) and is target-scoped out of the
/// wasm build. The pure-Rust encoders still produce a valid PNG; only the
/// lossless recompression pass is skipped.
#[cfg(target_arch = "wasm32")]
fn optimize_png(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::decode::{decode, flatten_on_white};
    use crate::policy::{is_graphic_like, Class};

    #[test]
    fn document_ladder_starts_lossless_and_ends_with_palette_plus_scale() {
        let l = ladder(Class::Document);
        assert_eq!(
            l[0],
            PngRung {
                max_colors: None,
                scale: 1.0
            }
        );
        assert!(l.iter().any(|r| r.max_colors == Some(256)));
        assert!(l.iter().any(|r| r.scale < 0.5));
    }

    #[test]
    fn photo_ladder_never_quantises() {
        assert!(ladder(Class::Photo).iter().all(|r| r.max_colors.is_none()));
    }

    #[test]
    fn ladder_has_a_rung_at_each_class_quality_floor() {
        assert!(ladder(Class::Document)
            .iter()
            .any(|r| (r.scale - 0.50).abs() < 1e-6));
        assert!(ladder(Class::Photo)
            .iter()
            .any(|r| (r.scale - 0.30).abs() < 1e-6));
    }

    #[test]
    fn lossless_rung_is_byte_identical_to_input_pixels() {
        let png = include_bytes!("../../tests/fixtures/tiny.png");
        let d = decode(png).unwrap();
        let out = encode_png(
            &d.rgba,
            d.w,
            d.h,
            &PngRung {
                max_colors: None,
                scale: 1.0,
            },
        )
        .unwrap();
        let back = decode(&out).unwrap();
        assert_eq!(back.rgba, d.rgba);
    }

    #[test]
    fn palette_rung_reduces_colour_count_and_size() {
        let d = decode(include_bytes!("../../tests/fixtures/screenshot.png")).unwrap();
        let a = encode_png(
            &d.rgba,
            d.w,
            d.h,
            &PngRung {
                max_colors: None,
                scale: 1.0,
            },
        )
        .unwrap();
        let b = encode_png(
            &d.rgba,
            d.w,
            d.h,
            &PngRung {
                max_colors: Some(64),
                scale: 1.0,
            },
        )
        .unwrap();
        assert!(b.len() < a.len());
        let back = decode(&b).unwrap();
        let distinct: std::collections::HashSet<_> =
            back.rgba.chunks(4).map(|p| (p[0], p[1], p[2])).collect();
        assert!(distinct.len() <= 64);
    }

    #[test]
    fn graphic_likeness_gates_quantisation() {
        assert!(is_graphic_like(
            &decode(include_bytes!("../../tests/fixtures/screenshot.png"))
                .map(|d| flatten_on_white(&d))
                .unwrap()
        ));
        assert!(!is_graphic_like(
            &decode(include_bytes!("../../tests/fixtures/photo.jpg"))
                .map(|d| flatten_on_white(&d))
                .unwrap()
        ));
    }
}
