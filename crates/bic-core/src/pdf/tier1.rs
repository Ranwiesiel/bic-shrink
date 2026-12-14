//! Tier 1: DCTDecode and FlateDecode image XObject recompression. Text,
//! vectors and fonts are left byte-for-byte untouched; only image streams
//! (including their soft/stencil masks) change.

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};

use anyhow::Context as _;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::exec::{CancelToken, Cancelled};
use crate::image::{decode, encode_jpeg, flatten_on_white, resize_rgb, Decoded};
use crate::pdf::analyse::{flate_inline_data, inline_channels, PdfAnalysis};
use crate::policy::{Rgb8Image, Subsampling};

/// Hard ceiling on bytes inflated from one untrusted image stream. The bound
/// stops a zlib bomb from allocating, but must still admit real high-resolution
/// scans: a 40-megapixel RGB page image needs ~120 MB of samples and is common
/// in large conference proceedings and scanned books. 256 MB covers those
/// while capping a hostile stream's allocation at a quarter of a gigabyte.
const MAX_SAMPLE_BYTES: usize = 256 * 1024 * 1024;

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
    cancel: &CancelToken,
) -> anyhow::Result<Tier1Stats> {
    let mut stats = Tier1Stats {
        images_rewritten: 0,
        bytes_before: 0,
        bytes_after: 0,
    };
    let masks = mask_ids(doc);

    for image in &analysis.images {
        // A large scanned PDF spends most of its time here; check between
        // rewrites so a Cancel reaches the engine before the next image.
        if cancel.is_cancelled() {
            return Err(Cancelled.into());
        }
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

        // One unreadable image must not fail the whole document: leave its
        // original stream in place and keep compressing the rest. All fallible
        // work happens before the first mutation so a failure cannot leave a
        // half-rewritten base with a stale SMask.
        let rewrite = (|| -> anyhow::Result<()> {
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
                return Ok(());
            }

            let decoded = read_image(doc, id).with_context(|| format!("decoding image {id:?}"))?;

            // Alpha lives in a separate mask stream: flattening it onto white
            // here would bake a background into the base and leave a stale
            // SMask behind.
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

            // Downsample only: an image already below the target DPI is
            // re-encoded at its native resolution. `analyse` always sets a
            // positive fallback DPI, so the zero case is purely defensive.
            let scale = if image.effective_dpi > 0.0 {
                (cfg.target_dpi / image.effective_dpi).min(1.0)
            } else {
                1.0
            };
            let resized = resize_rgb(&rgb, scale);
            // PDFs are Document policy: 4:4:4 chroma preserves text-like edges.
            let encoded = encode_jpeg(&resized, cfg.quality, Subsampling::Y444)
                .with_context(|| format!("encoding DCT image {id:?}"))?;

            // Pre-flight the SMask object before touching the base stream.
            if let Some(mask_id) = smask {
                let _ = doc
                    .get_object(mask_id)
                    .and_then(Object::as_stream)
                    .with_context(|| format!("SMask {mask_id:?} is missing or not a stream"))?;
            }
            let encoded_alpha = match (smask, &alpha) {
                (Some(mask_id), Some(alpha)) => {
                    let plane = resize_gray(alpha, decoded.w, decoded.h, resized.w, resized.h);
                    Some(
                        deflate(&plane)
                            .with_context(|| format!("encoding SMask of image {mask_id:?}"))?,
                    )
                }
                _ => None,
            };

            // Infallible commit from here on.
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
            // Predictor/colour decode parameters belong to Flate streams;
            // leaving them on a DCTDecode stream would corrupt the decoded
            // image. The output is DeviceRGB with identity decoding, so
            // /Decode (checked before decoding) must not survive either.
            let _ = stream.dict.remove(b"DecodeParms");
            let _ = stream.dict.remove(b"Decode");

            stats.images_rewritten += 1;

            // The mask must track the base's new dimensions: a stale full-size
            // SMask would describe a different image after downsampling.
            if let (Some(mask_id), Some(encoded_alpha)) = (smask, encoded_alpha) {
                let mask_stream = doc
                    .get_object_mut(mask_id)
                    .and_then(Object::as_stream_mut)
                    .with_context(|| format!("SMask {mask_id:?} is not a stream"))?;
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
                let _ = mask_stream.dict.remove(b"Decode");
            }
            Ok(())
        })();

        if let Err(err) = rewrite {
            // The frozen report vocabulary has no "image skipped" variant, so
            // the diagnostic stream is the only channel. The output PDF keeps
            // this image's original stream, exactly as the input had it.
            eprintln!("bic: skipping image {id:?}: {err:#}");
        }
    }

    rewrite_inline_images(doc, analysis, cfg, &mut stats, cancel)?;

    Ok(stats)
}

/// Replace every inventoried `BI … EI` span with a `q … cm /ImN Do Q` that
/// paints a newly created image XObject over exactly the same rectangle.
///
/// The span's end came from the length implied by `/W`, `/H`, `/BPC` and `/CS`
/// (or, for Flate data, from the exact zlib consumption), never from a raw scan
/// for the bytes `EI`. That distinction is what keeps binary data intact.
fn rewrite_inline_images(
    doc: &mut Document,
    analysis: &PdfAnalysis,
    cfg: &Tier1Cfg,
    stats: &mut Tier1Stats,
    cancel: &CancelToken,
) -> anyhow::Result<()> {
    if let Some(reason) = &analysis.inline_error {
        anyhow::bail!("{reason}");
    }

    // Several pages can share one /Contents stream, and a Form can be reached
    // from several callers. Analysis records one inline image per owner, but
    // the bytes exist once: dedupe by (stream, span) and keep every owner so the
    // single replacement is registered everywhere it must be visible.
    struct SpanGroup<'a> {
        image: &'a crate::pdf::analyse::ImageXObject,
        owners: Vec<(ObjectId, Dictionary)>,
    }
    let mut groups: HashMap<((u32, u16), usize), SpanGroup<'_>> = HashMap::new();
    for image in &analysis.images {
        if image.filter != "inline" {
            continue;
        }
        let inline = image
            .inline
            .as_ref()
            .context("inline image has no stream span")?;
        let key = (inline.stream_id, inline.span_start);
        let owner = (
            (inline.resources_owner.0, inline.resources_owner.1),
            inline.effective_resources.clone(),
        );
        if let Some(group) = groups.get_mut(&key) {
            if !group.owners.iter().any(|(id, _)| *id == owner.0) {
                group.owners.push(owner);
            }
        } else {
            groups.insert(
                key,
                SpanGroup {
                    image,
                    owners: vec![owner],
                },
            );
        }
    }
    let mut by_stream: HashMap<(u32, u16), Vec<SpanGroup<'_>>> = HashMap::new();
    for (key, group) in groups {
        by_stream.entry(key.0).or_default().push(group);
    }

    for (stream_id, mut groups) in by_stream {
        let original = doc
            .get_object(stream_id)
            .with_context(|| format!("missing inline image stream {stream_id:?}"))?
            .as_stream()
            .with_context(|| format!("object {stream_id:?} is not a stream"))?
            .content
            .clone();
        // Replace from the end so earlier byte offsets stay valid.
        groups.sort_by_key(|group| {
            std::cmp::Reverse(
                group
                    .image
                    .inline
                    .as_ref()
                    .map(|r| r.span_start)
                    .unwrap_or(0),
            )
        });
        let mut patched = original.clone();
        for group in groups {
            // Inline batches can be long; check before each rewrite so Cancel
            // is observed here too, not just for image XObjects.
            if cancel.is_cancelled() {
                return Err(Cancelled.into());
            }
            let image = group.image;
            let inline = image.inline.as_ref().context("inline image has no span")?;
            let data_filter = inline.data_filter.as_str();
            let raw = match data_filter {
                "" | "FlateDecode" | "Fl" => {
                    let cs = match image.colorspace.as_str() {
                        "Gray" => "DeviceGray",
                        "RGB" => "DeviceRGB",
                        "CMYK" => "DeviceCMYK",
                        other => other,
                    };
                    let expected = (image.width as usize)
                        .checked_mul(image.height as usize)
                        .and_then(|pixels| pixels.checked_mul(inline_channels(cs.as_bytes())))
                        .context("inline image sample count overflow")?;
                    anyhow::ensure!(
                        expected <= MAX_SAMPLE_BYTES,
                        "inline image needs {expected} sample bytes, above the {MAX_SAMPLE_BYTES} byte limit"
                    );
                    if data_filter.is_empty() {
                        original
                            .get(inline.data_start..inline.data_end)
                            .context("inline image data span is out of bounds")?
                            .to_vec()
                    } else {
                        flate_inline_data(&original, inline.data_start, expected)
                            .with_context(|| format!("decoding inline image at {stream_id:?}"))?
                            .1
                    }
                }
                other => anyhow::bail!("unsupported inline image filter {other}"),
            };

            let cs = match image.colorspace.as_str() {
                "Gray" => "DeviceGray",
                "RGB" => "DeviceRGB",
                "CMYK" => "DeviceCMYK",
                other => other,
            };
            let rgba = samples_to_rgba(
                &raw,
                image.width,
                image.height,
                &ColourModel::Direct(base_colour(cs.as_bytes())?),
            )
            .with_context(|| format!("expanding inline image samples at {stream_id:?}"))?;
            let decoded = Decoded {
                w: image.width,
                h: image.height,
                rgba,
                had_alpha: false,
                icc: None,
            };
            let rgb = flatten_on_white(&decoded);
            let scale = if image.effective_dpi > 0.0 {
                (cfg.target_dpi / image.effective_dpi).min(1.0)
            } else {
                1.0
            };
            let resized = resize_rgb(&rgb, scale);
            let encoded = encode_jpeg(&resized, cfg.quality, Subsampling::Y444)
                .context("encoding inline image as DCTDecode")?;
            let encoded_len = encoded.len();
            let new_id = add_image_object(doc, &resized, encoded);
            let name = format!("ImI{}", new_id.0);
            for (owner, effective_resources) in &group.owners {
                add_xobject_to_resource(doc, *owner, name.as_bytes(), new_id, effective_resources)?;
            }

            // Inline images and image XObjects both paint the unit square; the
            // CTM at the BI site already carries the physical size. Adding an
            // extra W/H scale would compound it and enlarge the image by W*H.
            let replacement = format!(" q 1 0 0 1 0 0 cm /{} Do Q ", name).into_bytes();
            patched.splice(inline.span_start..inline.span_end, replacement);
            stats.bytes_before = stats
                .bytes_before
                .saturating_add((inline.data_end - inline.data_start) as u64);
            stats.bytes_after = stats.bytes_after.saturating_add(encoded_len as u64);
            stats.images_rewritten += 1;
        }

        let stream = doc
            .get_object_mut(stream_id)
            .with_context(|| format!("missing inline image stream {stream_id:?}"))?
            .as_stream_mut()
            .with_context(|| format!("object {stream_id:?} is not a stream"))?;
        stream.content = patched;
        stream
            .dict
            .set(b"Length", Object::Integer(stream.content.len() as i64));
    }
    Ok(())
}

/// Append a DCTDecode image XObject and return its id.
fn add_image_object(doc: &mut Document, image: &Rgb8Image, jpeg: Vec<u8>) -> ObjectId {
    let mut dict = Dictionary::new();
    dict.set(b"Type", Object::Name(b"XObject".to_vec()));
    dict.set(b"Subtype", Object::Name(b"Image".to_vec()));
    dict.set(b"Width", Object::Integer(i64::from(image.w)));
    dict.set(b"Height", Object::Integer(i64::from(image.h)));
    dict.set(b"ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set(b"BitsPerComponent", Object::Integer(8));
    dict.set(b"Filter", Object::Name(b"DCTDecode".to_vec()));
    let next = doc
        .objects
        .keys()
        .map(|id| id.0)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let id = (next, 0);
    doc.objects
        .insert(id, Object::Stream(Stream::new(dict, jpeg)));
    // The writer builds the xref from this cached maximum, not from the map.
    doc.max_id = doc.max_id.max(next);
    if let Ok(size) = doc.trailer.get(b"Size").and_then(Object::as_i64) {
        doc.trailer
            .set(b"Size", Object::Integer(size.max(i64::from(next) + 1)));
    }
    id
}

/// Where a dictionary resolved through an object reference should be written.
enum DictTarget {
    Inline,
    Reference(ObjectId),
}

fn dict_holder(obj: &Object) -> anyhow::Result<&Dictionary> {
    match obj {
        Object::Dictionary(dict) => Ok(dict),
        Object::Stream(stream) => Ok(&stream.dict),
        _ => anyhow::bail!("object is not a dictionary or stream"),
    }
}

fn dict_holder_mut(obj: &mut Object) -> anyhow::Result<&mut Dictionary> {
    match obj {
        Object::Dictionary(dict) => Ok(dict),
        Object::Stream(stream) => Ok(&mut stream.dict),
        _ => anyhow::bail!("object is not a dictionary or stream"),
    }
}

/// Register `name → image_id` under a Page or Form's `/Resources /XObject`,
/// resolving (and preserving) indirect resource dictionaries.
fn add_xobject_to_resource(
    doc: &mut Document,
    owner: ObjectId,
    name: &[u8],
    image_id: ObjectId,
    effective_resources: &Dictionary,
) -> anyhow::Result<()> {
    let (mut resources, resources_target) = {
        let owner_obj = doc
            .get_object(owner)
            .with_context(|| format!("missing resource owner {owner:?}"))?;
        match dict_holder(owner_obj)?.get(b"Resources") {
            Ok(Object::Reference(id)) => (
                doc.get_object(*id)
                    .and_then(Object::as_dict)
                    .with_context(|| format!("missing resource dictionary {id:?}"))?
                    .clone(),
                DictTarget::Reference(*id),
            ),
            Ok(Object::Dictionary(dict)) => (dict.clone(), DictTarget::Inline),
            // No own /Resources: start from the resources that were actually
            // in scope for this inline image instead of an empty dictionary.
            // Otherwise inherited fonts and sibling XObjects would be shadowed.
            Err(_) => (effective_resources.clone(), DictTarget::Inline),
            _ => anyhow::bail!("/Resources is not a dictionary"),
        }
    };

    let (mut xobjects, xobjects_target) = match resources.get(b"XObject") {
        Ok(Object::Reference(id)) => (
            doc.get_object(*id)
                .and_then(Object::as_dict)
                .with_context(|| format!("missing /XObject dictionary {id:?}"))?
                .clone(),
            DictTarget::Reference(*id),
        ),
        Ok(Object::Dictionary(dict)) => (dict.clone(), DictTarget::Inline),
        Err(_) => (Dictionary::new(), DictTarget::Inline),
        _ => anyhow::bail!("/XObject is not a dictionary"),
    };
    xobjects.set(name, Object::Reference(image_id));
    match xobjects_target {
        DictTarget::Reference(id) => {
            *doc.get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .with_context(|| format!("missing /XObject dictionary {id:?}"))? = xobjects;
        }
        DictTarget::Inline => {
            resources.set(b"XObject", Object::Dictionary(xobjects));
        }
    }
    match resources_target {
        DictTarget::Reference(id) => {
            *doc.get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .with_context(|| format!("missing resource dictionary {id:?}"))? = resources;
        }
        DictTarget::Inline => {
            dict_holder_mut(doc.get_object_mut(owner)?)?
                .set(b"Resources", Object::Dictionary(resources));
        }
    }
    Ok(())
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
    // A non-identity /Decode maps samples before painting. We do not implement
    // that mapping, so re-encoding as if it were identity would silently change
    // the rendered image; refuse the image explicitly instead.
    ensure_identity_decode(&stream.dict)?;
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
            let predictor = params
                .and_then(|p| p.get(b"Predictor").ok())
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(1);
            let samples_expected = (w as usize)
                .checked_mul(h as usize)
                .and_then(|pixels| pixels.checked_mul(model.channels()))
                .context("image sample count overflow")?;
            // PNG predictors carry one extra filter byte per row.
            let overhead = if (10..=15).contains(&predictor) {
                h as usize
            } else {
                0
            };
            let limit = samples_expected
                .checked_add(overhead)
                .context("inflated length overflow")?;
            anyhow::ensure!(
                limit <= MAX_SAMPLE_BYTES,
                "image {id:?} needs {limit} sample bytes, above the {MAX_SAMPLE_BYTES} byte limit"
            );
            let inflated = inflate(&stream.content, limit)
                .with_context(|| format!("inflating image {id:?}"))?;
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

/// Reject any `/Decode` that is not the identity mapping (`[[0 1], …]`).
fn ensure_identity_decode(dict: &Dictionary) -> anyhow::Result<()> {
    let Ok(obj) = dict.get(b"Decode") else {
        return Ok(());
    };
    let Object::Array(values) = obj else {
        anyhow::bail!("/Decode must be an array");
    };
    anyhow::ensure!(values.len() % 2 == 0, "/Decode must contain value pairs");
    for pair in values.as_chunks::<2>().0 {
        let low = pair[0]
            .as_float()
            .map_err(|_| anyhow::anyhow!("non-numeric /Decode entry"))?;
        let high = pair[1]
            .as_float()
            .map_err(|_| anyhow::anyhow!("non-numeric /Decode entry"))?;
        anyhow::ensure!(
            low == 0.0 && high == 1.0,
            "non-identity /Decode is not supported"
        );
    }
    Ok(())
}

/// Inflate at most `limit` bytes plus one sentinel byte. The extra byte proves
/// the stream has no additional decompressed payload, and the `take` keeps a
/// malicious zlib stream from allocating without bound.
fn inflate(data: &[u8], limit: usize) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(
        limit <= MAX_SAMPLE_BYTES,
        "inflate limit {limit} is too large"
    );
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    let read = decoder
        .by_ref()
        .take(limit.saturating_add(1) as u64)
        .read_to_end(&mut out)?;
    anyhow::ensure!(
        read <= limit,
        "inflated stream exceeds the {limit} byte limit"
    );
    let mut extra = [0u8; 1];
    anyhow::ensure!(
        decoder.read(&mut extra)? == 0,
        "trailing payload after the expected {limit} bytes"
    );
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
    let count = (hival + 1) as usize;
    let needed = count
        .checked_mul(base.channels())
        .context("indexed palette length overflow")?;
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
                inflate(&stream.content, needed).context("inflating the /Indexed /Lookup stream")?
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
    let needed = pixels
        .checked_mul(channels)
        .context("sample buffer size overflow")?;
    anyhow::ensure!(
        samples.len() >= needed,
        "image needs {needed} sample bytes, got {}",
        samples.len()
    );
    let mut rgba = Vec::with_capacity(pixels.checked_mul(4).context("RGBA buffer size overflow")?);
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

/// Positive integer parameter from `/DecodeParms`, saturating hostile values
/// to `usize::MAX` so the caller's checked arithmetic rejects them.
fn param_usize(params: Option<&Dictionary>, key: &[u8], default: usize) -> usize {
    params
        .and_then(|p| p.get(key).ok())
        .and_then(|o| o.as_i64().ok())
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(default)
        .max(1)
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
    let columns = param_usize(params, b"Columns", w as usize);
    let colors = param_usize(params, b"Colors", channels);
    let bits = param_usize(params, b"BitsPerComponent", 8).max(8);
    anyhow::ensure!(bits == 8, "unsupported predictor bit depth {bits}");
    let bpp = colors
        .checked_mul(bits)
        .and_then(|v| v.checked_div(8))
        .context("predictor bytes per pixel overflow")?;
    let row = columns
        .checked_mul(bpp)
        .context("predictor row length overflow")?;
    // Hostile /Columns must not drive an allocation larger than the stream we
    // actually received.
    anyhow::ensure!(
        row > 0 && row <= data.len(),
        "predictor row length {row} exceeds the {} byte stream",
        data.len()
    );

    match predictor {
        2 => {
            let needed = row
                .checked_mul(h as usize)
                .context("TIFF predictor length overflow")?;
            anyhow::ensure!(data.len() >= needed, "TIFF predictor stream is too short");
            let mut out = Vec::with_capacity(needed);
            out.extend_from_slice(&data[..needed]);
            for line in out.chunks_exact_mut(row) {
                for i in colors..line.len() {
                    line[i] = line[i].wrapping_add(line[i - colors]);
                }
            }
            Ok(out)
        }
        10..=15 => {
            let stride = row
                .checked_add(1)
                .context("PNG predictor stride overflow")?;
            let needed = stride
                .checked_mul(h as usize)
                .context("PNG predictor length overflow")?;
            anyhow::ensure!(data.len() >= needed, "PNG predictor stream is too short");
            let samples = row
                .checked_mul(h as usize)
                .context("PNG predictor sample length overflow")?;
            let mut out = Vec::with_capacity(samples);
            let mut previous = vec![0u8; row];
            let mut current = vec![0u8; row];
            for y in 0..h as usize {
                let base = stride
                    .checked_mul(y)
                    .context("PNG predictor row offset overflow")?;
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
    for pixel in decoded.rgba.as_chunks::<4>().0 {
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
    let plane: Vec<u8> = decoded
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[0])
        .collect();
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
    resized
        .data
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| p[0])
        .collect()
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

    /// A soft mask must describe exactly the same rectangle as its parent.
    fn assert_smask_matches_base(doc: &lopdf::Document, id: (u32, u16)) {
        let base = doc.get_object(id).unwrap().as_stream().unwrap();
        let bw = base.dict.get(b"Width").unwrap().as_i64().unwrap();
        let bh = base.dict.get(b"Height").unwrap().as_i64().unwrap();
        let mask = doc
            .get_object(mask_ref(doc, id, b"SMask"))
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(mask.dict.get(b"Width").unwrap().as_i64().unwrap(), bw);
        assert_eq!(mask.dict.get(b"Height").unwrap().as_i64().unwrap(), bh);
        assert_eq!(
            mask.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"FlateDecode"
        );
        assert_eq!(
            mask.dict.get(b"ColorSpace").unwrap().as_name().unwrap(),
            b"DeviceGray"
        );
    }

    fn raw_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref_at = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    fn stream_object(dict: &[u8], data: &[u8]) -> Vec<u8> {
        let prefix = dict.strip_suffix(b">>").expect("dict must end with >>");
        let mut out = prefix.to_vec();
        out.extend_from_slice(format!(" /Length {} >>\nstream\n", data.len()).as_bytes());
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream");
        out
    }

    /// One-page PDF whose sole image is `/Im0`, placed at 72 dpi.
    fn one_image_pdf(dims: (u32, u32), color: &str, extra: &str, data: &[u8]) -> Vec<u8> {
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"q 200 0 0 100 0 0 cm /Im0 Do Q\n"),
            stream_object(
                format!(
                    "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} /BitsPerComponent 8 /Filter /FlateDecode{} >>",
                    dims.0, dims.1, color, extra
                )
                .as_bytes(),
                data,
            ),
        ];
        raw_pdf(&objects)
    }

    /// DCT-independent masked PDF: a 200x100 Flate base with a tiny 1x1 SMask
    /// whose re-encoded plane necessarily grows when the base is downsampled.
    fn tiny_smask_pdf() -> Vec<u8> {
        let base = deflate(&vec![100u8; 200 * 100 * 3]).unwrap();
        let mask = deflate(&[128]).unwrap();
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"q 200 0 0 100 0 0 cm /Im0 Do Q\n"),
            stream_object(
                b"<< /Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /SMask 6 0 R >>",
                &base,
            ),
            stream_object(
                b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode >>",
                &mask,
            ),
        ];
        raw_pdf(&objects)
    }

    /// Regression: a real high-resolution scan (75 MB of RGB samples, above
    /// the old 64 MB ceiling) must be recompressed, not fail the document.
    #[test]
    fn large_legitimate_image_is_recompressed() {
        let big = deflate(&vec![128u8; 5000 * 5000 * 3]).unwrap();
        let mut doc =
            lopdf::Document::load_mem(&one_image_pdf((5000, 5000), "/DeviceRGB", "", &big))
                .unwrap();
        let analysis = analyse(&doc);
        let stats = tier1(
            &mut doc,
            &analysis,
            &Tier1Cfg {
                target_dpi: 72.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .expect("a 75 MB sample image must not abort tier 1");
        assert_eq!(stats.images_rewritten, 1);
        let img = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        assert_eq!(
            img.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
        assert!(smask_before > 0, "fixture has no smask");
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let smask_after = first_smask_len(&doc, &a);
        assert!(smask_after > 0, "smask was dropped");
        // The mask may grow when re-encoded; it must still match the base.
        assert_smask_matches_base(&doc, a.images[0].obj_id);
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
            &CancelToken::new(),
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
        assert!(smask_before > 0, "fixture has no smask");
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let img = doc.get_object(id).unwrap().as_stream().unwrap();
        assert_eq!(
            img.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
        assert!(img.dict.get(b"SMask").is_ok());
        assert!(first_smask_len(&doc, &a) > 0);
        assert_smask_matches_base(&doc, id);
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
            &CancelToken::new(),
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

    #[test]
    fn non_identity_decode_image_is_skipped_not_misrendered() {
        // /Decode [1 0] inverts gray samples. Ignoring it would produce a
        // visually different image while claiming success. Skipping leaves the
        // original stream (with its /Decode) untouched, so nothing is
        // mis-rendered and the rest of the document still compresses.
        let pdf = one_image_pdf(
            (4, 4),
            "/DeviceGray",
            " /Decode [1 0]",
            &deflate(&[0u8; 16]).unwrap(),
        );
        let mut doc = lopdf::Document::load_mem(&pdf).unwrap();
        let a = analyse(&doc);
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 92,
            },
            &CancelToken::new(),
        )
        .expect("a bad /Decode must be skipped, not fail the document");
        assert_eq!(stats.images_rewritten, 0);
        let stream = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        assert_eq!(
            stream.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"FlateDecode"
        );
        assert!(stream.dict.get(b"Decode").is_ok());
    }

    #[test]
    fn identity_decode_is_removed_from_rewritten_stream() {
        let pdf = one_image_pdf(
            (4, 4),
            "/DeviceGray",
            " /Decode [0 1]",
            &deflate(&[0u8; 16]).unwrap(),
        );
        let mut doc = lopdf::Document::load_mem(&pdf).unwrap();
        let a = analyse(&doc);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 92,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let img = doc
            .get_object(a.images[0].obj_id)
            .unwrap()
            .as_stream()
            .unwrap();
        assert!(img.dict.get(b"Decode").is_err());
        assert_eq!(
            img.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
    }

    #[test]
    fn smask_dimensions_follow_base_even_when_reencode_grows() {
        let mut doc = lopdf::Document::load_mem(&tiny_smask_pdf()).unwrap();
        let a = analyse(&doc);
        let base_id = a.images[0].obj_id;
        let mask_id = mask_ref(&doc, base_id, b"SMask");
        let original_mask_bytes = doc
            .get_object(mask_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .len();

        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 40.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        assert_smask_matches_base(&doc, base_id);
        let base = doc.get_object(base_id).unwrap().as_stream().unwrap();
        let bw = base.dict.get(b"Width").unwrap().as_i64().unwrap() as usize;
        let bh = base.dict.get(b"Height").unwrap().as_i64().unwrap() as usize;
        assert!(bw < 200 && bh < 100, "base was not downsampled");
        // The 1x1 source mask compressed to a handful of bytes; the resized
        // plane necessarily re-encodes larger. Growth must not leave the mask
        // describing the pre-downsample rectangle.
        assert!(
            deflate(&vec![128u8; bw * bh]).unwrap().len() > original_mask_bytes,
            "this test needs a scenario where the mask re-encode grows"
        );
        let alpha = decode_xobject(&doc, mask_id);
        assert_eq!((alpha.w, alpha.h), (bw as u32, bh as u32));
        assert_eq!(alpha.rgba.len(), bw * bh * 4);
    }

    #[test]
    fn hostile_decodeparms_are_skipped_without_panic() {
        for predictor in [2, 15] {
            let extra = format!(
                " /DecodeParms << /Predictor {predictor} /Columns 9223372036854775807 /Colors 3 /BitsPerComponent 8 >>"
            );
            let pdf = one_image_pdf((4, 4), "/DeviceRGB", &extra, &deflate(&[0u8; 64]).unwrap());
            let mut doc = lopdf::Document::load_mem(&pdf).unwrap();
            let a = analyse(&doc);
            let stats = tier1(
                &mut doc,
                &a,
                &Tier1Cfg {
                    target_dpi: 150.0,
                    quality: 75,
                },
                &CancelToken::new(),
            )
            .expect("predictor {predictor}: hostile /DecodeParms must be skipped, not panic");
            assert_eq!(stats.images_rewritten, 0);
            let stream = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
            assert_eq!(
                stream.dict.get(b"Filter").unwrap().as_name().unwrap(),
                b"FlateDecode"
            );
        }
    }

    #[test]
    fn finds_and_rewrites_an_inline_image_nested_in_a_form_xobject() {
        let mut doc = lopdf::Document::load(fixture("nested-inline.pdf")).unwrap();
        let a = analyse(&doc);
        assert_eq!(
            a.images.iter().filter(|i| i.filter == "inline").count(),
            1,
            "inline image inside a Form XObject was missed"
        );
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        assert!(stats.images_rewritten >= 1);
    }

    /// The fixture's compressed data deliberately contains `b"EI"`. A raw scan
    /// for that delimiter would truncate the image and leave garbage behind;
    /// the length implied by /W /H /BPC /CS must locate the real EI instead.
    #[test]
    fn inline_image_ei_bytes_inside_data_do_not_truncate_the_span() {
        use crate::pdf::analyse::scan_inline_images;

        let doc = lopdf::Document::load(fixture("nested-inline.pdf")).unwrap();
        let form = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        let content = &form.content;
        let spans = scan_inline_images(content).unwrap();
        assert_eq!(spans.len(), 1);
        let span = &spans[0];
        assert!(
            content[span.data_start..span.data_end]
                .windows(2)
                .any(|pair| pair == b"EI"),
            "fixture no longer exercises the false-EI case"
        );
        assert_eq!(&content[span.data_end..span.data_end + 3], b"\nEI");
        assert_eq!((span.width, span.height, span.bpc), (200, 100, 8));
    }

    /// `Tj` exists only inside the Form, not in the page content stream.
    #[test]
    fn finds_text_inside_a_form_xobject() {
        let doc = lopdf::Document::load(fixture("nested-inline.pdf")).unwrap();
        let page_content = &doc.get_object((4, 0)).unwrap().as_stream().unwrap().content;
        assert!(!String::from_utf8_lossy(page_content).contains("Tj"));
        assert!(analyse(&doc).has_text);
    }

    /// A Form that invokes itself (directly or through another Form) must not
    /// recurse forever, and the image inside it must still be inventoried.
    #[test]
    fn cycles_in_form_xobjects_terminate() {
        let mut inline = b"BI /W 4 /H 4 /BPC 8 /CS /DeviceRGB ID ".to_vec();
        inline.extend_from_slice(&[128u8; 4 * 4 * 3]);
        inline.extend_from_slice(b" EI\n");
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"/Fm0 Do\n"),
            stream_object(
                b"<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /Fm1 6 0 R >> >> >>",
                b"BT (form) Tj ET /Fm1 Do\n",
            ),
            stream_object(
                b"<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /Fm0 5 0 R >> >> >>",
                &inline,
            ),
        ];
        let doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images.iter().filter(|i| i.filter == "inline").count(), 1);
        assert!(a.has_text, "text inside a Form reached through a cycle");
    }

    /// An inline image filter we cannot measure must surface as an explicit
    /// tier-1 error, never as a silently truncated rewrite.
    #[test]
    fn unsupported_inline_form_errors_explicitly() {
        let mut content = b"BI /W 4 /H 4 /BPC 8 /CS /DeviceRGB /F /DCTDecode ID ".to_vec();
        content.extend_from_slice(b"\xff\xd8\xff\xd9");
        content.extend_from_slice(b" EI\n");
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", &content),
        ];
        let mut doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert!(a.inline_error.is_some(), "analysis must report the form");
        let err = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").to_lowercase().contains("inline"),
            "expected an explicit inline-image error, got {err:#}"
        );
    }

    /// The placement matrix inside a Form must feed an image XObject's DPI;
    /// without recursion this falls back to `width / 8.5` (≈23.5 here).
    #[test]
    fn form_placement_matrix_sets_image_dpi() {
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"/Fm0 Do\n"),
            stream_object(
                b"<< /Type /XObject /Subtype /Form /BBox [0 0 200 100] /Resources << /XObject << /Im0 6 0 R >> >> >>",
                b"q 72 0 0 72 0 0 cm /Im0 Do Q\n",
            ),
            stream_object(
                b"<< /Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode >>",
                &[],
            ),
        ];
        let doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images.len(), 1);
        assert!(
            (a.images[0].effective_dpi - 200.0).abs() < 0.01,
            "Form placement was ignored: {}",
            a.images[0].effective_dpi
        );
    }

    /// Saving and reloading proves the patched content stream, the new image
    /// XObject and the Form's resource entry all survive serialisation.
    #[test]
    fn rewritten_inline_pdf_round_trips_with_a_valid_xobject() {
        let mut doc = lopdf::Document::load(fixture("nested-inline.pdf")).unwrap();
        let a = analyse(&doc);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        let reloaded = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(reloaded.get_pages().len(), 1);

        let form = reloaded.get_object((5, 0)).unwrap().as_stream().unwrap();
        let content = String::from_utf8_lossy(&form.content);
        assert!(!content.contains("BI "), "inline image survived: {content}");
        assert!(content.contains(" Do "), "no replacement XObject Do");
        assert!(content.contains("Tj"), "form text was lost");
        let xobjects = form
            .dict
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .unwrap()
            .as_dict()
            .unwrap();
        let refs: Vec<ObjectId> = xobjects
            .iter()
            .filter_map(|(_, value)| value.as_reference().ok())
            .collect();
        assert_eq!(refs.len(), 1, "replacement was not registered");
        let image = reloaded.get_object(refs[0]).unwrap().as_stream().unwrap();
        assert_eq!(
            image.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Image"
        );
        assert_eq!(
            image.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"DCTDecode"
        );
        // Dimensions follow the CTM DPI now. This synthetic Form paints the
        // inline image into the unit square (identity CTM => 200px / 1pt =
        // 14400 dpi), so a 150 dpi target legitimately shrinks it hard; the
        // old `width / 8.5` fallback happened to keep it at 200x100. This test
        // is about serialisation, so assert a real image, not an exact size.
        let w = image.dict.get(b"Width").unwrap().as_i64().unwrap();
        let h = image.dict.get(b"Height").unwrap().as_i64().unwrap();
        assert!((1..=200).contains(&w) && (1..=100).contains(&h), "{w}x{h}");
        assert!(!image.content.is_empty());
    }

    /// CTM scale axes (a, b, c, d) at the end of a content prefix. The painted
    /// bbox of a unit-square image is exactly these axes.
    fn ctm_at(prefix: &[u8]) -> [f32; 4] {
        let parsed = lopdf::content::Content::decode(prefix).unwrap();
        let mut stack = vec![[1.0f32, 0.0, 0.0, 1.0]];
        for op in &parsed.operations {
            match op.operator.as_str() {
                "q" => stack.push(*stack.last().unwrap()),
                "Q" => {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                }
                "cm" if op.operands.len() >= 6 => {
                    let v: Vec<f32> = op
                        .operands
                        .iter()
                        .take(6)
                        .map(|operand| operand.as_float().unwrap())
                        .collect();
                    let top = stack.last_mut().unwrap();
                    *top = [
                        top[0] * v[0] + top[1] * v[2],
                        top[0] * v[1] + top[1] * v[3],
                        top[2] * v[0] + top[3] * v[2],
                        top[2] * v[1] + top[3] * v[3],
                    ];
                }
                _ => {}
            }
        }
        *stack.last().unwrap()
    }

    fn tiny_inline_image(extra: &str) -> Vec<u8> {
        let mut bytes = format!("BI /W 4 /H 4 /BPC 8 /CS /DeviceRGB{extra} ID ").into_bytes();
        bytes.extend_from_slice(&[64u8; 4 * 4 * 3]);
        bytes.extend_from_slice(b" EI\n");
        bytes
    }

    /// Inline images paint the unit square, just like image XObjects. Scaling
    /// the replacement by the pixel dimensions would enlarge a 4x4 image 16x
    /// and compound any `cm` already in effect.
    #[test]
    fn inline_replacement_preserves_the_unit_square_placement() {
        let prefix = b"q 2 0 0 3 10 20 cm ";
        let mut form_content = prefix.to_vec();
        form_content.extend_from_slice(&tiny_inline_image(""));
        form_content.extend_from_slice(b"Q\n");
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"/Fm0 Do\n"),
            stream_object(
                b"<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << >> >>",
                &form_content,
            ),
        ];
        let mut doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images.iter().filter(|i| i.filter == "inline").count(), 1);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();

        let form = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        let after = String::from_utf8_lossy(&form.content);
        let do_at = after.find("/ImI").expect("replacement XObject Do");
        let before_bbox = ctm_at(prefix);
        let after_bbox = ctm_at(&form.content[..do_at]);
        assert_eq!(before_bbox, [2.0, 0.0, 0.0, 3.0]);
        assert_eq!(after_bbox, before_bbox, "painted bbox changed on rewrite");
        assert!(
            after.contains("1 0 0 1 0 0 cm"),
            "replacement must be identity: {after}"
        );
        assert!(
            !after.contains("4 0 0 4"),
            "replacement must not scale by pixel dimensions: {after}"
        );
    }

    /// A Flate inline image with /DecodeParms needs predictor reversal we do
    /// not implement; it must error, not be decoded as unprefiltered samples.
    #[test]
    fn flate_inline_image_with_decodeparms_is_rejected() {
        let mut content =
            b"BI /W 4 /H 4 /BPC 8 /CS /DeviceGray /F /FlateDecode /DP << /Predictor 12 /Columns 4 >> ID\n".to_vec();
        content.extend_from_slice(&deflate(&[0u8; 16]).unwrap());
        content.extend_from_slice(b" EI\n");
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", &content),
        ];
        let doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        let reason = a.inline_error.expect("/DP must be rejected");
        assert!(
            reason.contains("DP") || reason.contains("DecodeParms"),
            "unexpected reason: {reason}"
        );
    }

    /// A page inheriting /Resources from /Pages must not lose its fonts when a
    /// replacement XObject is registered on it.
    #[test]
    fn inherited_page_resources_survive_inline_rewrite() {
        let mut content = b"BT /F1 12 Tf 1 1 Td (x) Tj ET\n".to_vec();
        content.extend_from_slice(&tiny_inline_image(""));
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", &content),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ];
        let mut doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert!(a.has_text);
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let page = doc.get_object((3, 0)).unwrap().as_dict().unwrap();
        let resources = page.get(b"Resources").unwrap().as_dict().unwrap();
        let font = resources
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"F1")
            .unwrap()
            .as_reference()
            .unwrap();
        assert_eq!(font, (5, 0), "inherited font was shadowed");
        assert!(resources.get(b"XObject").is_ok());
    }

    /// A Form without its own /Resources relies on the caller's; the rewrite
    /// must keep those fonts reachable from the Form as well.
    #[test]
    fn form_without_resources_keeps_caller_fonts() {
        let mut form_content = b"BT /F1 12 Tf 1 1 Td (x) Tj ET\n".to_vec();
        form_content.extend_from_slice(&tiny_inline_image(""));
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream_object(b"<< >>", b"/Fm0 Do\n"),
            stream_object(
                b"<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] >>",
                &form_content,
            ),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ];
        let mut doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert!(a.has_text, "text inside a Form was not detected");
        tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let form = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        let resources = form.dict.get(b"Resources").unwrap().as_dict().unwrap();
        assert_eq!(
            resources
                .get(b"Font")
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"F1")
                .unwrap()
                .as_reference()
                .unwrap(),
            (6, 0),
            "caller font was shadowed on the Form"
        );
        assert!(resources.get(b"XObject").is_ok());
    }

    /// Two pages sharing one /Contents stream yield two inline inventory rows;
    /// tier 1 must patch the stream once and register one XObject on both pages.
    #[test]
    fn two_pages_sharing_a_content_stream_get_one_replacement() {
        let mut content = b"BT /F1 12 Tf 1 1 Td (x) Tj ET\n".to_vec();
        content.extend_from_slice(&tiny_inline_image(""));
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> >> /Contents 5 0 R >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> >> /Contents 5 0 R >>".to_vec(),
            stream_object(b"<< >>", &content),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ];
        let mut doc = lopdf::Document::load_mem(&raw_pdf(&objects)).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images.iter().filter(|i| i.filter == "inline").count(), 2);
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .unwrap();
        assert_eq!(stats.images_rewritten, 1);
        let shared = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        assert_eq!(
            shared.content.windows(4).filter(|w| *w == b"/ImI").count(),
            1,
            "duplicate replacement in shared stream"
        );
        let mut refs = Vec::new();
        for page_id in [(3, 0), (4, 0)] {
            let page = doc.get_object(page_id).unwrap().as_dict().unwrap();
            let xobjects = page
                .get(b"Resources")
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"XObject")
                .unwrap()
                .as_dict()
                .unwrap();
            let image_refs: Vec<ObjectId> = xobjects
                .iter()
                .filter_map(|(_, value)| value.as_reference().ok())
                .collect();
            assert_eq!(image_refs.len(), 1, "page {page_id:?} lost the image");
            refs.push(image_refs[0]);
        }
        assert_eq!(refs[0], refs[1], "pages must share the single replacement");
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        assert_eq!(
            lopdf::Document::load_mem(&bytes).unwrap().get_pages().len(),
            2
        );
    }

    #[test]
    fn tiny_stream_with_huge_dimensions_is_skipped_without_allocating() {
        let pdf = one_image_pdf(
            (100_000, 100_000),
            "/DeviceRGB",
            "",
            &deflate(&[0u8; 16]).unwrap(),
        );
        let mut doc = lopdf::Document::load_mem(&pdf).unwrap();
        let a = analyse(&doc);
        // The sample-size check fires before any allocation, so the hostile
        // image is skipped and the document still completes.
        let stats = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &CancelToken::new(),
        )
        .expect("a hostile image must be skipped, not fail the document");
        assert_eq!(stats.images_rewritten, 0);
        let stream = doc.get_object((5, 0)).unwrap().as_stream().unwrap();
        assert_eq!(
            stream.dict.get(b"Filter").unwrap().as_name().unwrap(),
            b"FlateDecode"
        );
    }

    #[test]
    fn tier1_stops_between_images_when_cancelled() {
        let mut doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let a = analyse(&doc);
        let cancel = CancelToken::new();
        cancel.cancel();
        let err = tier1(
            &mut doc,
            &a,
            &Tier1Cfg {
                target_dpi: 150.0,
                quality: 75,
            },
            &cancel,
        )
        .unwrap_err();
        assert!(err.downcast_ref::<crate::exec::Cancelled>().is_some());
    }
}
