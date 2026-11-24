//! Tier 1: DCTDecode and FlateDecode image XObject recompression. Text,
//! vectors and fonts are left byte-for-byte untouched; only image streams
//! (including their soft/stencil masks) change.

use std::collections::HashSet;
use std::io::{Read as _, Write as _};

use anyhow::Context as _;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::image::{decode, encode_jpeg, flatten_on_white, resize_rgb, Decoded};
use crate::pdf::analyse::PdfAnalysis;
use crate::policy::{Rgb8Image, Subsampling};

/// DPI and JPEG quality used for every recompressed image in the document.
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

/// Recompress DCTDecode and FlateDecode image XObjects at `cfg.target_dpi` /
/// `cfg.quality`.
///
/// Only image streams change: page content, text and fonts are never touched.
/// Images with any other filter (JPXDecode, multi-filter stacks, …) are left
/// alone, as are the mask streams attached to a parent image.
pub fn tier1(
    doc: &mut Document,
    analysis: &PdfAnalysis,
    cfg: &Tier1Cfg,
) -> anyhow::Result<Tier1Stats> {
    let mut stats = Tier1Stats {
        images_rewritten: 0,
        bytes_before: 0,
        bytes_after: 0,
    };
    let masks = mask_ids(doc);

    for image in &analysis.images {
        if image.filter != "DCTDecode" && image.filter != "FlateDecode" {
            continue;
        }
        if image.filter == "FlateDecode"
            && !matches!(
                image.colorspace.as_str(),
                "DeviceRGB" | "DeviceGray" | "DeviceCMYK" | "Indexed"
            )
        {
            // Colour spaces outside this tier's scope (ICCBased, Lab, …) must
            // not abort recompression of the rest of the document.
            continue;
        }
        let id = (image.obj_id.0, image.obj_id.1);
        if masks.contains(&id) || image.bpc != 8 {
            // Masks are rewritten through their parent; stencil and other
            // sub-byte images have no RGB samples to recompress here.
            continue;
        }

        let (smask, has_stencil_mask, is_image_mask) = {
            let stream = doc
                .get_object(id)
                .with_context(|| format!("missing image object {id:?}"))?
                .as_stream()
                .with_context(|| format!("object {id:?} is not a stream"))?;
            let smask = stream
                .dict
                .get(b"SMask")
                .ok()
                .and_then(|o| o.as_reference().ok());
            let has_stencil_mask = stream.dict.get(b"Mask").is_ok();
            let is_image_mask = stream
                .dict
                .get(b"ImageMask")
                .ok()
                .and_then(|o| o.as_bool().ok())
                .unwrap_or(false);
            (smask, has_stencil_mask, is_image_mask)
        };
        if is_image_mask {
            continue;
        }

        let decoded = read_image(doc, id).with_context(|| format!("decoding image {id:?}"))?;

        // Alpha lives in a separate mask stream: flattening it onto white here
        // would bake a background into the base and leave a stale SMask behind.
        let alpha = match smask {
            Some(mask_id) => Some(
                read_alpha(doc, mask_id, decoded.w, decoded.h)
                    .with_context(|| format!("decoding SMask of image {id:?}"))?,
            ),
            None => None,
        };
        let preserve_alpha = alpha.is_some() || has_stencil_mask;
        let rgb = if preserve_alpha {
            raw_rgb(&decoded)
        } else {
            flatten_on_white(&decoded)
        };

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
        // An Indexed palette was expanded to RGB samples while decoding.
        stream
            .dict
            .set(b"ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        stream.dict.set(b"BitsPerComponent", Object::Integer(8));
        // Predictor/colour decode parameters belong to Flate streams; leaving
        // them on a DCTDecode stream would corrupt the decoded image.
        let _ = stream.dict.remove(b"DecodeParms");

        stats.images_rewritten += 1;

        // The mask must track the base's new dimensions: a stale full-size
        // SMask would describe a different image after downsampling.
        if let (Some(mask_id), Some(alpha)) = (smask, alpha) {
            let plane = resize_gray(&alpha, decoded.w, decoded.h, resized.w, resized.h);
            if let Ok(encoded_alpha) = deflate(&plane) {
                let old_len = doc
                    .get_object(mask_id)
                    .and_then(Object::as_stream)
                    .map_or(0, |s| s.content.len());
                // Never grow the mask; a zlib re-encode at best compression
                // normally shrinks it, but the original stays if it does not.
                if !encoded_alpha.is_empty() && encoded_alpha.len() <= old_len {
                    if let Ok(mask_stream) =
                        doc.get_object_mut(mask_id).and_then(Object::as_stream_mut)
                    {
                        mask_stream.content = encoded_alpha;
                        mask_stream
                            .dict
                            .set(b"Width", Object::Integer(i64::from(resized.w)));
                        mask_stream
                            .dict
                            .set(b"Height", Object::Integer(i64::from(resized.h)));
                        mask_stream
                            .dict
                            .set(b"Filter", Object::Name(b"FlateDecode".to_vec()));
                        mask_stream
                            .dict
                            .set(b"ColorSpace", Object::Name(b"DeviceGray".to_vec()));
                        mask_stream
                            .dict
                            .set(b"BitsPerComponent", Object::Integer(8));
                        let _ = mask_stream.dict.remove(b"DecodeParms");
                    }
                }
            }
        }
    }

    Ok(stats)
}

/// Object IDs referenced as `/SMask` or `/Mask` by any image XObject.
fn mask_ids(doc: &Document) -> HashSet<ObjectId> {
    let mut ids = HashSet::new();
    for obj in doc.objects.values() {
        let Ok(stream) = obj.as_stream() else {
            continue;
        };
        if stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            != Some(b"Image")
        {
            continue;
        }
        for key in [b"SMask".as_slice(), b"Mask".as_slice()] {
            if let Ok(Object::Reference(id)) = stream.dict.get(key) {
                ids.insert(*id);
            }
        }
    }
    ids
}

/// Decode an image XObject's samples to straight RGBA. DCT bytes are already a
/// standalone JPEG; Flate bytes are inflated, unfiltered and expanded through
/// their colour space.
fn read_image(doc: &Document, id: ObjectId) -> anyhow::Result<Decoded> {
    let stream = doc.get_object(id)?.as_stream()?;
    let filter = match stream.dict.get(b"Filter") {
        Ok(Object::Name(name)) => name.clone(),
        Ok(Object::Array(array)) => array
            .iter()
            .find_map(|o| o.as_name().ok())
            .map(<[u8]>::to_vec)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    match filter.as_slice() {
        b"DCTDecode" => decode(&stream.content),
        b"FlateDecode" | b"" => {
            let w = dim(&stream.dict, b"Width")?;
            let h = dim(&stream.dict, b"Height")?;
            anyhow::ensure!(
                w > 0 && h > 0,
                "invalid image dimensions {w}x{h} for {id:?}"
            );
            let bpc = stream
                .dict
                .get(b"BitsPerComponent")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(8);
            anyhow::ensure!(bpc == 8, "unsupported image bit depth {bpc} for {id:?}");

            let model = colour_model(doc, stream.dict.get(b"ColorSpace").ok())?;
            let params = stream.dict.get(b"DecodeParms").ok().and_then(|o| match o {
                Object::Dictionary(d) => Some(d),
                Object::Reference(ref_id) => {
                    doc.get_object(*ref_id).ok().and_then(|o| o.as_dict().ok())
                }
                _ => None,
            });
            let inflated = inflate(&stream.content)?;
            let samples = undo_predictor(&inflated, params, w, h, model.channels())?;
            let rgba = samples_to_rgba(&samples, w, h, &model)
                .with_context(|| format!("expanding colour space of image {id:?}"))?;
            Ok(Decoded {
                w,
                h,
                rgba,
                had_alpha: false,
                icc: None,
            })
        }
        _ => anyhow::bail!(
            "unsupported image filter {}",
            String::from_utf8_lossy(&filter)
        ),
    }
}

fn dim(dict: &Dictionary, key: &[u8]) -> anyhow::Result<u32> {
    let value = dict
        .get(key)
        .with_context(|| format!("missing /{}", String::from_utf8_lossy(key)))?
        .as_i64()?;
    u32::try_from(value).map_err(|_| anyhow::anyhow!("invalid image dimension {value}"))
}

fn inflate(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    ZlibDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

fn deflate(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

#[derive(Clone, Copy)]
enum BaseColour {
    Gray,
    Rgb,
    Cmyk,
}

impl BaseColour {
    fn channels(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
            Self::Cmyk => 4,
        }
    }

    fn to_rgb(self, samples: &[u8]) -> [u8; 3] {
        match self {
            Self::Gray => [samples[0], samples[0], samples[0]],
            Self::Rgb => [samples[0], samples[1], samples[2]],
            Self::Cmyk => {
                let k = u16::from(samples[3]);
                let scale = |c: u8| ((u16::from(c) * (255 - k)) / 255) as u8;
                [scale(samples[0]), scale(samples[1]), scale(samples[2])]
            }
        }
    }
}

enum ColourModel {
    Direct(BaseColour),
    Indexed {
        base: BaseColour,
        lookup: Vec<u8>,
        count: usize,
    },
}

impl ColourModel {
    fn channels(&self) -> usize {
        match self {
            Self::Direct(base) => base.channels(),
            Self::Indexed { .. } => 1,
        }
    }
}

fn base_colour(name: &[u8]) -> anyhow::Result<BaseColour> {
    match name {
        b"DeviceGray" => Ok(BaseColour::Gray),
        b"DeviceRGB" => Ok(BaseColour::Rgb),
        b"DeviceCMYK" => Ok(BaseColour::Cmyk),
        _ => anyhow::bail!(
            "unsupported image colour space {}",
            String::from_utf8_lossy(name)
        ),
    }
}

fn colour_model(doc: &Document, cs: Option<&Object>) -> anyhow::Result<ColourModel> {
    let cs = cs.context("missing /ColorSpace")?;
    if let Object::Name(name) = cs {
        return Ok(ColourModel::Direct(base_colour(name)?));
    }
    let Object::Array(parts) = cs else {
        anyhow::bail!("unsupported /ColorSpace object");
    };
    if parts.first().and_then(|o| o.as_name().ok()) != Some(b"Indexed") {
        let name = parts
            .iter()
            .find_map(|o| o.as_name().ok())
            .context("no colour space name in array")?;
        return Ok(ColourModel::Direct(base_colour(name)?));
    }
    let base = parts.get(1).context("/Indexed has no base colour space")?;
    let base = match base {
        Object::Name(name) => base_colour(name)?,
        Object::Array(array) => base_colour(
            array
                .iter()
                .find_map(|o| o.as_name().ok())
                .context("no name in indexed base colour space")?,
        )?,
        _ => anyhow::bail!("unsupported indexed base colour space"),
    };
    let hival = parts
        .get(2)
        .and_then(|o| o.as_i64().ok())
        .context("/Indexed has no /hival")?;
    anyhow::ensure!(
        (0..=255).contains(&hival),
        "unsupported indexed /hival {hival}"
    );
    let lookup_obj = parts.get(3).context("/Indexed has no /Lookup")?;
    let lookup = match resolve(doc, lookup_obj)? {
        Object::String(bytes, _) => bytes,
        Object::Stream(stream) => {
            if stream
                .dict
                .get(b"Filter")
                .ok()
                .and_then(|o| o.as_name().ok())
                == Some(b"FlateDecode")
            {
                inflate(&stream.content)?
            } else {
                stream.content.clone()
            }
        }
        Object::Array(values) => values
            .iter()
            .map(|o| o.as_i64().map(|v| v as u8))
            .collect::<Result<Vec<_>, _>>()?,
        _ => anyhow::bail!("unsupported /Indexed lookup object"),
    };
    let count = (hival + 1) as usize;
    let needed = count
        .checked_mul(base.channels())
        .context("indexed palette length overflow")?;
    anyhow::ensure!(lookup.len() >= needed, "indexed /Lookup is too short");
    Ok(ColourModel::Indexed {
        base,
        lookup,
        count,
    })
}

fn resolve(doc: &Document, obj: &Object) -> anyhow::Result<Object> {
    match obj {
        Object::Reference(id) => Ok(doc.get_object(*id)?.clone()),
        _ => Ok(obj.clone()),
    }
}

fn samples_to_rgba(samples: &[u8], w: u32, h: u32, model: &ColourModel) -> anyhow::Result<Vec<u8>> {
    let pixels = (w as usize)
        .checked_mul(h as usize)
        .context("image dimensions overflow")?;
    let channels = model.channels();
    anyhow::ensure!(
        samples.len() >= pixels * channels,
        "image needs {} sample bytes, got {}",
        pixels * channels,
        samples.len()
    );
    let mut rgba = Vec::with_capacity(pixels * 4);
    for pixel in samples.chunks_exact(channels).take(pixels) {
        let rgb = match model {
            ColourModel::Direct(base) => base.to_rgb(pixel),
            ColourModel::Indexed {
                base,
                lookup,
                count,
            } => {
                let index = usize::from(pixel[0]);
                anyhow::ensure!(index < *count, "indexed sample {index} exceeds /hival");
                let entry = &lookup[index * base.channels()..(index + 1) * base.channels()];
                base.to_rgb(entry)
            }
        };
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    Ok(rgba)
}

/// TIFF predictor 2 and PNG predictors 10–15, as described by `/DecodeParms`.
fn undo_predictor(
    data: &[u8],
    params: Option<&Dictionary>,
    w: u32,
    h: u32,
    channels: usize,
) -> anyhow::Result<Vec<u8>> {
    let predictor = params
        .and_then(|p| p.get(b"Predictor").ok())
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(1);
    if predictor <= 1 {
        return Ok(data.to_vec());
    }
    let columns = params
        .and_then(|p| p.get(b"Columns").ok())
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(i64::from(w))
        .max(1) as usize;
    let colors = params
        .and_then(|p| p.get(b"Colors").ok())
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(channels as i64)
        .max(1) as usize;
    let bits = params
        .and_then(|p| p.get(b"BitsPerComponent").ok())
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(8)
        .max(8) as usize;
    anyhow::ensure!(bits == 8, "unsupported predictor bit depth {bits}");
    let bpp = colors * bits / 8;
    let row = columns
        .checked_mul(bpp)
        .context("predictor row length overflow")?;

    match predictor {
        2 => {
            anyhow::ensure!(
                data.len() >= row * h as usize,
                "TIFF predictor stream is too short"
            );
            let mut out = data[..row * h as usize].to_vec();
            for line in out.chunks_exact_mut(row) {
                for i in colors..line.len() {
                    line[i] = line[i].wrapping_add(line[i - colors]);
                }
            }
            Ok(out)
        }
        10..=15 => {
            anyhow::ensure!(
                data.len() >= (row + 1) * h as usize,
                "PNG predictor stream is too short"
            );
            let mut out = Vec::with_capacity(row * h as usize);
            let mut previous = vec![0u8; row];
            let mut current = vec![0u8; row];
            for y in 0..h as usize {
                let base = (row + 1) * y;
                let filter = data[base];
                current.copy_from_slice(&data[base + 1..base + 1 + row]);
                match filter {
                    0 => {}
                    1 => {
                        for i in bpp..row {
                            current[i] = current[i].wrapping_add(current[i - bpp]);
                        }
                    }
                    2 => {
                        for i in 0..row {
                            current[i] = current[i].wrapping_add(previous[i]);
                        }
                    }
                    3 => {
                        for i in 0..row {
                            let left = if i >= bpp {
                                u16::from(current[i - bpp])
                            } else {
                                0
                            };
                            current[i] = current[i]
                                .wrapping_add(((left + u16::from(previous[i])) / 2) as u8);
                        }
                    }
                    4 => {
                        for i in 0..row {
                            let left = if i >= bpp { current[i - bpp] } else { 0 };
                            let upper_left = if i >= bpp { previous[i - bpp] } else { 0 };
                            current[i] =
                                current[i].wrapping_add(paeth(left, previous[i], upper_left));
                        }
                    }
                    _ => anyhow::bail!("invalid PNG row filter {filter}"),
                }
                out.extend_from_slice(&current);
                std::mem::swap(&mut previous, &mut current);
            }
            Ok(out)
        }
        _ => anyhow::bail!("unsupported PDF predictor {predictor}"),
    }
}

fn paeth(left: u8, above: u8, upper_left: u8) -> u8 {
    let p = i32::from(left) + i32::from(above) - i32::from(upper_left);
    let dl = (p - i32::from(left)).abs();
    let da = (p - i32::from(above)).abs();
    let dul = (p - i32::from(upper_left)).abs();
    if dl <= da && dl <= dul {
        left
    } else if da <= dul {
        above
    } else {
        upper_left
    }
}

/// Straight RGB bytes from already-opaque samples, without compositing white.
fn raw_rgb(decoded: &Decoded) -> Rgb8Image {
    let mut data = Vec::with_capacity(decoded.w as usize * decoded.h as usize * 3);
    for pixel in decoded.rgba.chunks_exact(4) {
        data.extend_from_slice(&pixel[..3]);
    }
    Rgb8Image {
        w: decoded.w,
        h: decoded.h,
        data,
    }
}

/// Decode an SMask's gray samples; resample to the parent's dimensions when
/// the two stream dictionaries disagree.
fn read_alpha(doc: &Document, id: ObjectId, w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
    let decoded = read_image(doc, id)?;
    anyhow::ensure!(decoded.w > 0 && decoded.h > 0, "empty SMask {id:?}");
    let plane: Vec<u8> = decoded.rgba.chunks_exact(4).map(|p| p[0]).collect();
    if (decoded.w, decoded.h) != (w, h) {
        Ok(resize_gray(&plane, decoded.w, decoded.h, w, h))
    } else {
        Ok(plane)
    }
}

/// Resize an 8-bit gray plane by resizing replicated RGB samples, then taking
/// one channel back. This matches the Lanczos3 path used for the base image.
fn resize_gray(gray: &[u8], w: u32, h: u32, new_w: u32, new_h: u32) -> Vec<u8> {
    if (w, h) == (new_w, new_h) {
        return gray.to_vec();
    }
    let mut rgb = Vec::with_capacity(gray.len() * 3);
    for &value in gray {
        rgb.extend_from_slice(&[value, value, value]);
    }
    let scale = new_w as f32 / w as f32;
    let resized = resize_rgb(&Rgb8Image { w, h, data: rgb }, scale);
    resized.data.chunks_exact(3).map(|p| p[0]).collect()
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

    /// Decode an image XObject the same way the tier does; lets a test compare
    /// pixels before and after recompression without depending on the filter.
    fn decode_xobject(doc: &lopdf::Document, id: (u32, u16)) -> Decoded {
        read_image(doc, (id.0, id.1)).unwrap()
    }

    fn first_smask_len(doc: &lopdf::Document, a: &PdfAnalysis) -> usize {
        for image in &a.images {
            let obj = doc.get_object((image.obj_id.0, image.obj_id.1)).unwrap();
            let stream = obj.as_stream().unwrap();
            let Ok(Object::Reference(id)) = stream.dict.get(b"SMask") else {
                continue;
            };
            let Ok(Object::Stream(mask)) = doc.get_object(*id) else {
                continue;
            };
            return mask.content.len();
        }
        0
    }

    fn mask_ref(doc: &lopdf::Document, id: (u32, u16), key: &[u8]) -> ObjectId {
        let obj = doc.get_object((id.0, id.1)).unwrap();
        obj.as_stream()
            .unwrap()
            .dict
            .get(key)
            .unwrap()
            .as_reference()
            .unwrap()
    }

    fn pixel_at(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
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

    #[test]
    fn recompresses_flate_encoded_images() {
        let mut doc = lopdf::Document::load(fixture("flate-images.pdf")).unwrap();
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
        assert!(stats.images_rewritten >= 1);
        assert!(stats.bytes_after < stats.bytes_before);
    }

    #[test]
    fn preserves_smask_so_transparency_survives() {
        let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
        let a = analyse(&doc);
        let smask_before = first_smask_len(&doc, &a);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
        let smask_after = first_smask_len(&doc, &a);
        assert!(smask_after > 0, "smask was dropped");
        assert!(smask_after <= smask_before);
    }

    #[test]
    fn recompressing_a_png_predictor_image_round_trips_pixels() {
        let mut doc = lopdf::Document::load(fixture("predictor.pdf")).unwrap();
        let a = analyse(&doc);
        let before = decode_xobject(&doc, a.images[0].obj_id);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 100_000.0,
                quality: 92,
            },
        )
        .unwrap();
        let after = decode_xobject(&doc, a.images[0].obj_id);
        assert_eq!((after.w, after.h), (before.w, before.h));
        // mean per-channel difference must be small at near-lossless settings
        let diff: u64 = before
            .rgba
            .iter()
            .zip(&after.rgba)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum();
        assert!(diff / (before.rgba.len() as u64) < 12);
    }

    /// The DCT path used to flatten onto white even for masked images and left
    /// the SMask at the old dimensions. Both halves of the fix are observable
    /// when the parent is downsampled.
    #[test]
    fn downsampled_masked_image_keeps_alpha_at_new_dimensions() {
        let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
        let a = analyse(&doc);
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 40.0,
                quality: 75,
            },
        )
        .unwrap();
        assert_eq!(stats.images_rewritten, 3);

        let base = doc
            .get_object(a.images[0].obj_id)
            .unwrap()
            .as_stream()
            .unwrap();
        let w: i64 = base.dict.get(b"Width").unwrap().as_i64().unwrap();
        let h: i64 = base.dict.get(b"Height").unwrap().as_i64().unwrap();
        assert!(w < i64::from(a.images[0].width));

        let mask = doc
            .get_object(mask_ref(&doc, a.images[0].obj_id, b"SMask"))
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(mask.dict.get(b"Width").unwrap().as_i64().unwrap(), w);
        assert_eq!(mask.dict.get(b"Height").unwrap().as_i64().unwrap(), h);
        assert_eq!(
            mask.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"FlateDecode"
        );
        assert_eq!(
            mask.dict.get(b"ColorSpace").unwrap().as_name().unwrap(),
            b"DeviceGray"
        );
        let alpha = decode_xobject(&doc, mask_ref(&doc, a.images[0].obj_id, b"SMask"));
        assert_eq!((alpha.w, alpha.h), (w as u32, h as u32));
        assert_eq!(alpha.rgba.len(), (w * h * 4) as usize);
    }

    #[test]
    fn masked_base_is_never_composited_onto_white() {
        let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
        let a = analyse(&doc);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
        let after = decode_xobject(&doc, a.images[0].obj_id);
        // The left half is red in the source; white flattening would erase it.
        let left = pixel_at(&after.rgba, after.w, 10, 10);
        assert!(
            left[0] > 180 && left[1] < 60 && left[2] < 60,
            "transparent red pixels were flattened: {left:?}"
        );
    }

    #[test]
    fn recompresses_a_tiff_predictor_image() {
        let mut doc = lopdf::Document::load(fixture("predictor.pdf")).unwrap();
        let a = analyse(&doc);
        let before = decode_xobject(&doc, a.images[1].obj_id);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 100_000.0,
                quality: 92,
            },
        )
        .unwrap();
        let after = decode_xobject(&doc, a.images[1].obj_id);
        assert_eq!((after.w, after.h), (before.w, before.h));
        let diff: u64 = before
            .rgba
            .iter()
            .zip(&after.rgba)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum();
        assert!(diff / (before.rgba.len() as u64) < 12);
    }

    #[test]
    fn expands_indexed_colours_to_device_rgb() {
        let mut doc = lopdf::Document::load(fixture("flate-images.pdf")).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images[1].colorspace, "Indexed");
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 100_000.0,
                quality: 92,
            },
        )
        .unwrap();
        let img = doc
            .get_object(a.images[1].obj_id)
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(
            img.dict.get(b"ColorSpace").unwrap().as_name().unwrap(),
            b"DeviceRGB"
        );
        assert_eq!(
            img.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
        let after = decode_xobject(&doc, a.images[1].obj_id);
        for (x, expected) in [(0u32, 0u8), (1, 1), (2, 2), (3, 3)] {
            let p = pixel_at(&after.rgba, after.w, x, 0);
            match expected {
                0 => assert!(p[0] > 180 && p[1] < 70 && p[2] < 70, "{p:?}"),
                1 => assert!(p[1] > 180 && p[0] < 70 && p[2] < 70, "{p:?}"),
                2 => assert!(p[2] > 180 && p[0] < 70 && p[1] < 70, "{p:?}"),
                _ => assert!(p[0] > 180 && p[1] > 180 && p[2] < 70, "{p:?}"),
            }
        }
    }

    #[test]
    fn recompresses_a_flate_image_with_smask() {
        let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
        let a = analyse(&doc);
        let idx = a
            .images
            .iter()
            .position(|i| i.filter == "FlateDecode" && i.has_smask)
            .unwrap();
        let id = a.images[idx].obj_id;
        let smask_before = first_smask_len(&doc, &a);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
        let img = doc.get_object(id).unwrap().as_stream().unwrap();
        assert_eq!(
            img.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
        assert!(img.dict.get(b"SMask").is_ok());
        assert!(first_smask_len(&doc, &a) > 0);
        assert!(first_smask_len(&doc, &a) <= smask_before);
    }

    #[test]
    fn preserves_stencil_mask_reference() {
        let mut doc = lopdf::Document::load(fixture("smask.pdf")).unwrap();
        let a = analyse(&doc);
        let idx = a
            .images
            .iter()
            .position(|i| {
                doc.get_object((i.obj_id.0, i.obj_id.1))
                    .unwrap()
                    .as_stream()
                    .unwrap()
                    .dict
                    .get(b"Mask")
                    .is_ok()
            })
            .unwrap();
        let id = a.images[idx].obj_id;
        let mask_id = mask_ref(&doc, id, b"Mask");
        let before = doc
            .get_object(mask_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .clone();
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
        )
        .unwrap();
        assert_eq!(mask_ref(&doc, id, b"Mask"), mask_id);
        assert_eq!(
            doc.get_object(mask_id)
                .unwrap()
                .as_stream()
                .unwrap()
                .content,
            before
        );
    }
}
