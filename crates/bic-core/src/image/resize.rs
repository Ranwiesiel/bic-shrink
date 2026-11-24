use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::policy::Rgb8Image;

/// Resize an RGB8 image with Lanczos3. A `scale` of 1.0 returns a clone without
/// allocating a resampler. Any other scale is rounded to whole output pixels
/// (at least 1×1).
pub fn resize_rgb(img: &Rgb8Image, scale: f32) -> Rgb8Image {
    if scale == 1.0 {
        return img.clone();
    }

    let w = ((img.w as f32 * scale).round() as u32).max(1);
    let h = ((img.h as f32 * scale).round() as u32).max(1);

    let src = match ImageRef::new(img.w, img.h, &img.data, PixelType::U8x3) {
        Ok(src) => src,
        Err(_) => return img.clone(),
    };
    let mut dst = Image::new(w, h, PixelType::U8x3);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    let mut resizer = Resizer::new();
    if resizer.resize(&src, &mut dst, &options).is_err() {
        return img.clone();
    }

    Rgb8Image {
        w,
        h,
        data: dst.into_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_one_is_a_no_op() {
        let img = Rgb8Image {
            w: 2,
            h: 2,
            data: vec![1; 12],
        };
        let out = resize_rgb(&img, 1.0);
        assert_eq!((out.w, out.h), (2, 2));
        assert_eq!(out.data, img.data);
    }

    #[test]
    fn shrinking_changes_dimensions_and_pixel_count() {
        let img = Rgb8Image {
            w: 8,
            h: 4,
            data: (0..96).map(|i| i as u8).collect(),
        };
        let out = resize_rgb(&img, 0.5);
        assert_eq!((out.w, out.h), (4, 2));
        assert_eq!(out.data.len(), 4 * 2 * 3);
    }
}
