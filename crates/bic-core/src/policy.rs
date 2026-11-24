use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::probe::{Kind, Probe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Document,
    Photo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subsampling {
    Y444,
    Y420,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Policy {
    pub q_floor: u8,
    pub q_max: u8,
    pub s_floor: f32,
    pub subsampling: Subsampling,
}

/// Decoded RGB pixels. `data` holds `w * h` tightly packed three-byte pixels.
#[derive(Debug, Clone)]
pub struct Rgb8Image {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Default quality policy for a content class (spec §7.2).
pub fn policy_for(class: Class) -> Policy {
    match class {
        Class::Document => Policy {
            q_floor: 70,
            q_max: 92,
            s_floor: 0.50,
            subsampling: Subsampling::Y444,
        },
        Class::Photo => Policy {
            q_floor: 60,
            q_max: 88,
            s_floor: 0.30,
            subsampling: Subsampling::Y420,
        },
    }
}

/// Explicit `--allow-lower-quality` tier; never selected by a preset (spec §6.2).
pub fn policy_lower(_class: Class) -> Policy {
    Policy {
        q_floor: 25,
        q_max: 92,
        s_floor: 0.15,
        subsampling: Subsampling::Y420,
    }
}

/// Graphic-like means few distinct colours and low mean saturation on a 256×256
/// nearest-neighbour spatial sample (spec §6.3 / §7.3). 65,536 samples keep the
/// `< 50,000 distinct colours` gate meaningful; a 64×64 sample (4,096 pixels)
/// could never exceed it and collapsed the predicate to saturation alone.
/// This is the single definition shared with the PNG rung gate; do not duplicate
/// the predicate there.
pub fn is_graphic_like(img: &Rgb8Image) -> bool {
    const SAMPLE: usize = 256;
    const MAX_DISTINCT: usize = 50_000;
    const MAX_SATURATION: f32 = 0.15;

    let w = img.w as usize;
    let h = img.h as usize;
    let expected = match w.checked_mul(h).and_then(|n| n.checked_mul(3)) {
        Some(n) => n,
        None => return true, // no trustworthy evidence of a photo
    };
    if expected == 0 || img.data.len() < expected {
        return true;
    }

    let mut colours: HashSet<u32> = HashSet::new();
    let mut saturation_sum = 0.0f32;
    let mut samples = 0usize;

    for sy in 0..SAMPLE {
        let y = (sy * h) / SAMPLE;
        for sx in 0..SAMPLE {
            let x = (sx * w) / SAMPLE;
            let i = (y * w + x) * 3;
            let (r, g, b) = (img.data[i], img.data[i + 1], img.data[i + 2]);
            colours.insert(((r as u32) << 16) | ((g as u32) << 8) | b as u32);

            let max = r.max(g).max(b) as f32;
            let min = r.min(g).min(b) as f32;
            saturation_sum += if max == 0.0 { 0.0 } else { (max - min) / max };
            samples += 1;
        }
    }

    colours.len() < MAX_DISTINCT && saturation_sum / (samples as f32) < MAX_SATURATION
}

/// Content classification used by the preset verbs (spec §7.3).
/// No pixels or low confidence falls back to `Document`, the safer failure mode.
pub fn classify(probe: &Probe, pixels: Option<&Rgb8Image>) -> Class {
    if probe.kind == Kind::Pdf {
        return Class::Document;
    }
    if probe.exif_make.is_some() {
        return Class::Photo;
    }
    match pixels {
        Some(img) if !is_graphic_like(img) => Class::Photo,
        _ => Class::Document,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Kind, Probe};

    fn solid(w: u32, h: u32) -> Rgb8Image {
        Rgb8Image {
            w,
            h,
            data: vec![128; (w * h) as usize * 3],
        }
    }

    fn screenshot_like() -> Rgb8Image {
        let (w, h) = (640u32, 480u32);
        let mut data = vec![255u8; (w * h) as usize * 3];
        for y in (0..h).step_by(8) {
            for x in (0..w).step_by(8) {
                let i = ((y * w + x) as usize) * 3;
                data[i] = 0;
                data[i + 1] = 0;
                data[i + 2] = 0;
            }
        }
        Rgb8Image { w, h, data }
    }

    /// 65,536 pixels carrying 50 × 32 × 32 = 51,200 distinct near-grey colours
    /// (175..=224 base plus 0..=31 offsets on G and B). Max channel <= 255 and
    /// mean saturation ~= 0.095, so only the colour-count gate can reject it.
    fn many_low_saturation_colours() -> Rgb8Image {
        let (w, h) = (256u32, 256u32);
        let mut data = Vec::with_capacity((w * h) as usize * 3);
        for i in 0..(w * h) as usize {
            let v = 175u8 + (i % 50) as u8;
            let d1 = ((i / 50) % 32) as u8;
            let d2 = ((i / (50 * 32)) % 32) as u8;
            data.extend_from_slice(&[v, v + d1, v + d2]);
        }
        Rgb8Image { w, h, data }
    }

    #[test]
    fn document_and_photo_policies_match_spec() {
        let d = policy_for(Class::Document);
        assert_eq!((d.q_floor, d.q_max), (70, 92));
        assert_eq!(d.s_floor, 0.50);
        assert_eq!(d.subsampling, Subsampling::Y444);

        let p = policy_for(Class::Photo);
        assert_eq!((p.q_floor, p.q_max), (60, 88));
        assert_eq!(p.s_floor, 0.30);
        assert_eq!(p.subsampling, Subsampling::Y420);
    }

    #[test]
    fn lower_tier_policy_matches_spec() {
        let l = policy_lower(Class::Document);
        assert_eq!((l.q_floor, l.s_floor), (25, 0.15));
    }

    #[test]
    fn pdf_is_always_a_document() {
        let p = Probe {
            kind: Kind::Pdf,
            ..Default::default()
        };
        assert_eq!(classify(&p, None), Class::Document);
    }

    #[test]
    fn exif_camera_make_implies_photo() {
        let p = Probe {
            kind: Kind::Jpeg,
            exif_make: Some("Apple".into()),
            ..Default::default()
        };
        assert_eq!(classify(&p, Some(&solid(640, 480))), Class::Photo);
    }

    #[test]
    fn flat_screenshot_with_few_colours_implies_document() {
        let p = Probe {
            kind: Kind::Png,
            ..Default::default()
        };
        assert_eq!(classify(&p, Some(&screenshot_like())), Class::Document);
    }

    #[test]
    fn screenshot_like_is_graphic_like() {
        assert!(is_graphic_like(&screenshot_like()));
    }

    #[test]
    fn many_low_saturation_colours_are_photo_like() {
        // A 64x64 sample sees at most 4,096 colours, so the < 50,000 gate could
        // never fire and this low-saturation photo would be called a document.
        assert!(!is_graphic_like(&many_low_saturation_colours()));
    }
}
