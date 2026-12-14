use std::io::Cursor;

use ::image::imageops::{flip_horizontal, flip_vertical, rotate180, rotate270, rotate90};
use ::image::RgbaImage;

use crate::policy::Rgb8Image;

/// Upright RGBA pixels plus the metadata later encoders need. Orientation has
/// already been applied: `rgba` is laid out top-down as it should be displayed.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub had_alpha: bool,
    pub icc: Option<Vec<u8>>,
}

/// Decode any format the `image` crate understands into straight (non-premul-
/// tiplied) RGBA8. EXIF orientation is applied to the pixels here, before any
/// resize or re-encode, so callers never see sideways data.
pub fn decode(bytes: &[u8]) -> anyhow::Result<Decoded> {
    let img = ::image::load_from_memory(bytes)?.to_rgba8();
    let had_alpha = img.pixels().any(|pixel| pixel.0[3] < 255);
    let upright = apply_orientation(img, orientation(bytes));
    let (w, h) = upright.dimensions();

    Ok(Decoded {
        w,
        h,
        rgba: upright.into_raw(),
        had_alpha,
        icc: None,
    })
}

/// Composite straight RGBA over white: `out = (src * a + 255 * (255 - a)) / 255`.
pub fn flatten_on_white(d: &Decoded) -> Rgb8Image {
    let mut data = Vec::with_capacity(d.w as usize * d.h as usize * 3);
    for pixel in d.rgba.as_chunks::<4>().0 {
        let a = pixel[3] as u32;
        for &channel in &pixel[..3] {
            data.push(((channel as u32 * a + 255 * (255 - a)) / 255) as u8);
        }
    }
    Rgb8Image {
        w: d.w,
        h: d.h,
        data,
    }
}

/// Byte-level recognition of the common small sRGB ICC profile header. This is
/// not a colour-science check: it only compares the profile-length and colour-
/// space fields, so a profile claiming to be sRGB is treated as sRGB.
pub fn icc_is_srgb(icc: &[u8]) -> bool {
    const SRGB_PROFILE_LENGTH: &[u8] = &[0, 0, 2, 12]; // 0x020c bytes
    const RGB_COLOUR_SPACE: &[u8] = b"RGB "; // ICC header bytes 16..20

    icc.len() >= 20 && &icc[..4] == SRGB_PROFILE_LENGTH && &icc[16..20] == RGB_COLOUR_SPACE
}

/// EXIF Orientation (0x0112) in the PRIMARY IFD; absent or malformed means "1".
fn orientation(bytes: &[u8]) -> u16 {
    let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .unwrap_or(1) as u16
}

fn apply_orientation(img: RgbaImage, orientation: u16) -> RgbaImage {
    match orientation {
        2 => flip_horizontal(&img),
        3 => rotate180(&img),
        4 => flip_vertical(&img),
        5 => rotate90(&flip_vertical(&img)), // transpose
        6 => rotate90(&img),
        7 => rotate90(&flip_horizontal(&img)), // transverse
        8 => rotate270(&img),
        _ => img,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_exif_orientation_before_returning_pixels() {
        // 4x2 image, orientation 6 (rotate 90 CW) -> expect 2x4
        let d = decode(include_bytes!("../../tests/fixtures/orient6.jpg")).unwrap();
        assert_eq!((d.w, d.h), (2, 4));
    }

    #[test]
    fn reports_alpha_presence() {
        assert!(
            decode(include_bytes!("../../tests/fixtures/rgba.png"))
                .unwrap()
                .had_alpha
        );
        assert!(
            !decode(include_bytes!("../../tests/fixtures/tiny.png"))
                .unwrap()
                .had_alpha
        );
    }

    #[test]
    fn flattening_composites_transparent_pixels_onto_white() {
        let d = decode(include_bytes!("../../tests/fixtures/rgba.png")).unwrap();
        let flat = flatten_on_white(&d);
        assert_eq!(flat.data.len(), (flat.w * flat.h * 3) as usize);
        assert_eq!(&flat.data[0..3], &[255, 255, 255]);
    }
}
