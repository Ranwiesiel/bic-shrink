//! Read-only PDF inventory: page count, image XObjects, text, signatures,
//! encryption. Nothing here rasterises or rewrites a page.

use std::collections::{HashMap, HashSet};
use std::fmt;

use flate2::{Decompress, FlushDecompress, Status};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

/// Hard ceiling on the decoded sample buffer of one untrusted inline image.
const MAX_INLINE_SAMPLE_BYTES: usize = 64 * 1024 * 1024;

/// Where an inline image lives, so tier 1 can replace the exact `BI … EI` span
/// and register the replacement XObject in the right resource dictionary.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineRef {
    /// Content stream object holding the `BI … EI` bytes.
    pub stream_id: (u32, u16),
    /// Page or Form whose `/Resources /XObject` receives the replacement.
    pub resources_owner: (u32, u16),
    pub span_start: usize,
    pub span_end: usize,
    pub data_start: usize,
    pub data_end: usize,
    /// `""` for uncompressed data, otherwise the inline image's data filter.
    pub data_filter: String,
    /// Resources visible where the inline image is painted (own + inherited,
    /// or the caller's for a Form). Used when registering the replacement so
    /// an owner with no own `/Resources` does not lose inherited fonts.
    pub effective_resources: Dictionary,
}

/// One image XObject found in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageXObject {
    pub obj_id: (u32, u16),
    pub pixels: u32,
    pub width: u32,
    pub height: u32,
    pub filter: String,
    pub bpc: u8,
    pub colorspace: String,
    pub has_smask: bool,
    pub effective_dpi: f32,
    /// Set only for inline images; `obj_id` then names their content stream.
    pub inline: Option<InlineRef>,
}

/// Everything the compression tiers need to know about a PDF before touching it.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfAnalysis {
    pub page_count: u32,
    pub images: Vec<ImageXObject>,
    pub image_bytes: u64,
    pub non_image_bytes: u64,
    pub has_text: bool,
    pub encrypted: bool,
    pub signed: bool,
    /// An inline image whose form cannot be measured safely. Analysis is
    /// read-only, so it records the reason here; tier 1 turns it into an
    /// explicit error instead of silently leaving a corrupt rewrite.
    pub inline_error: Option<String>,
}

/// Analyse an already-loaded document. Analysis never mutates `doc`.
pub fn analyse(doc: &Document) -> PdfAnalysis {
    let page_count = u32::try_from(doc.get_pages().len()).unwrap_or(u32::MAX);
    let encrypted = doc.is_encrypted();

    let mut images = Vec::new();
    let mut image_by_id: HashMap<ObjectId, usize> = HashMap::new();
    // Byte counters cover stream payloads only: image XObjects versus every
    // other stream in the document.
    let mut image_bytes = 0u64;
    let mut non_image_bytes = 0u64;
    let mut signed = false;

    for (&id, obj) in &doc.objects {
        signed |= is_signature(obj);
        let Some(stream) = obj.as_stream().ok() else {
            continue;
        };
        if let Some(image) = image_from_stream(id, stream) {
            image_by_id.insert(id, images.len());
            images.push(image);
            image_bytes = image_bytes.saturating_add(stream.content.len() as u64);
        } else {
            non_image_bytes = non_image_bytes.saturating_add(stream.content.len() as u64);
        }
    }

    // Page content and every reachable Form XObject are walked for placement
    // matrices, inline images and `Tj`/`TJ`. A visited set makes XObject
    // reference cycles (including a Form invoking itself) terminate.
    let mut has_text = false;
    let mut inline_images = Vec::new();
    let mut inline_error = None;
    let mut visited_forms = HashSet::new();
    for page_id in doc.page_iter() {
        let resources = page_resources(doc, page_id);
        for stream_id in page_content_ids(doc, page_id) {
            let Ok(stream) = doc.get_object(stream_id).and_then(Object::as_stream) else {
                continue;
            };
            let content = stream.content.clone();
            walk_content(
                doc,
                stream_id,
                page_id,
                &content,
                Matrix::identity(),
                &resources,
                &mut visited_forms,
                &image_by_id,
                &mut images,
                &mut inline_images,
                &mut has_text,
                &mut inline_error,
            );
        }
    }
    images.extend(inline_images);

    for image in &mut images {
        if image.effective_dpi <= 0.0 {
            // Fallback: assume the image fills a US-Letter page 8.5in wide.
            // `pixels / (8.5in * 72pt/in)` reduces to `width / 8.5`.
            image.effective_dpi = image.width as f32 / 8.5;
        }
    }

    PdfAnalysis {
        page_count,
        images,
        image_bytes,
        non_image_bytes,
        has_text,
        encrypted,
        signed,
        inline_error,
    }
}

/// Merge a page's resources with every ancestor's, nearest wins.
///
/// lopdf's `get_page_resources` only follows *indirect* `/Resources` on
/// ancestors, so a direct resource dictionary on `/Pages` would otherwise be
/// missed and later shadowed by the replacement XObject's registration.
fn page_resources(doc: &Document, page_id: ObjectId) -> Dictionary {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut current = Some(page_id);
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Ok(node) = doc.get_object(id).and_then(Object::as_dict) else {
            break;
        };
        let own = node
            .get(b"Resources")
            .ok()
            .and_then(|resources| match resources {
                Object::Dictionary(dict) => Some(dict.clone()),
                Object::Reference(ref_id) => doc
                    .get_object(*ref_id)
                    .and_then(Object::as_dict)
                    .ok()
                    .cloned(),
                _ => None,
            });
        chain.push(own);
        current = node
            .get(b"Parent")
            .ok()
            .and_then(|parent| parent.as_reference().ok());
    }
    let mut merged = Dictionary::new();
    for resources in chain.iter().rev().flatten() {
        merge_dict(&mut merged, resources);
    }
    merged
}

fn merge_dict(dst: &mut Dictionary, src: &Dictionary) {
    for (key, value) in src.iter() {
        dst.set(key.clone(), value.clone());
    }
}

/// Object ids of a page's `/Contents`, including arrays of streams.
fn page_content_ids(doc: &Document, page_id: ObjectId) -> Vec<ObjectId> {
    let Ok(page) = doc.get_object(page_id).and_then(Object::as_dict) else {
        return Vec::new();
    };
    match page.get(b"Contents") {
        Ok(Object::Reference(id)) => vec![*id],
        Ok(Object::Array(values)) => values
            .iter()
            .filter_map(|o| o.as_reference().ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn is_form(doc: &Document, id: ObjectId) -> bool {
    doc.get_object(id)
        .and_then(Object::as_stream)
        .is_ok_and(|stream| {
            stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                == Some(b"Form")
        })
}

/// A Form inherits the caller's resources unless it declares its own.
fn form_resources(doc: &Document, form: &Dictionary, parent: &Dictionary) -> Dictionary {
    match form.get(b"Resources") {
        Ok(Object::Dictionary(dict)) => dict.clone(),
        Ok(Object::Reference(id)) => doc
            .get_object(*id)
            .and_then(Object::as_dict)
            .map(Dictionary::clone)
            .unwrap_or_else(|_| parent.clone()),
        _ => parent.clone(),
    }
}

fn matrix_from_dict(dict: &Dictionary) -> Matrix {
    match dict.get(b"Matrix") {
        Ok(Object::Array(values)) => matrix_from_operands(&values).unwrap_or_else(Matrix::identity),
        _ => Matrix::identity(),
    }
}

/// Walk one content stream (a page's or a Form's) and recurse into the Forms it
/// invokes. `resources_owner` is the Page/Form whose resources the stream uses.
#[allow(clippy::too_many_arguments)]
fn walk_content(
    doc: &Document,
    stream_id: ObjectId,
    resources_owner: ObjectId,
    content: &[u8],
    ctm: Matrix,
    resources: &Dictionary,
    visited_forms: &mut HashSet<ObjectId>,
    image_by_id: &HashMap<ObjectId, usize>,
    xobject_images: &mut [ImageXObject],
    inline_images: &mut Vec<ImageXObject>,
    has_text: &mut bool,
    inline_error: &mut Option<String>,
) {
    let spans = match scan_inline_images(content) {
        Ok(spans) => spans,
        Err(err) => {
            // Read-only analysis cannot fail. Record the reason; tier 1 turns
            // it into an explicit error rather than writing a corrupt stream.
            if inline_error.is_none() {
                *inline_error = Some(err.to_string());
            }
            Vec::new()
        }
    };
    // lopdf's content parser rejects filtered inline images, so replace each
    // `BI … EI` span with spaces of equal length before decoding the operators.
    let masked = mask_inline_images(content, &spans);

    // Final review: an inline image paints into the unit square, so its DPI is
    // `pixels / (CTM point width / 72)` — exactly the XObject formula. Using the
    // old `width / 8.5` fallback reported a small logo as ~23 dpi and dragged
    // the global min-DPI search down until real scans were destroyed.
    let ctms = inline_ctms(&masked, &spans, ctm);
    for (span, span_ctm) in spans.iter().zip(ctms) {
        let mut image = ImageXObject {
            obj_id: (stream_id.0, stream_id.1),
            pixels: (span.width as u64)
                .saturating_mul(span.height as u64)
                .min(u32::MAX as u64) as u32,
            width: span.width,
            height: span.height,
            filter: "inline".to_string(),
            bpc: span.bpc,
            colorspace: String::from_utf8_lossy(&span.color_space).into_owned(),
            has_smask: false,
            effective_dpi: 0.0,
            inline: Some(InlineRef {
                stream_id: (stream_id.0, stream_id.1),
                resources_owner: (resources_owner.0, resources_owner.1),
                span_start: span.span_start,
                span_end: span.span_end,
                data_start: span.data_start,
                data_end: span.data_end,
                data_filter: String::from_utf8_lossy(&span.filter).into_owned(),
                effective_resources: resources.clone(),
            }),
        };
        image.effective_dpi = dpi_from_ctm(&image, &span_ctm);
        inline_images.push(image);
    }

    let Ok(parsed) = Content::decode(&masked) else {
        return;
    };
    let mut xobjects = HashMap::new();
    collect_xobjects(doc, resources, &mut xobjects);

    // `q`/`Q` push and pop the CTM; `cm` post-multiplies it. An image XObject is
    // painted into the unit square transformed by the CTM at its `Do`.
    let mut ctm_stack = vec![ctm];
    for op in &parsed.operations {
        match op.operator.as_str() {
            "q" => ctm_stack.push(*ctm_stack.last().unwrap()),
            "Q" => {
                if ctm_stack.len() > 1 {
                    ctm_stack.pop();
                }
            }
            "cm" => {
                if let Some(placed) = matrix_from_operands(&op.operands) {
                    let top = ctm_stack.last_mut().unwrap();
                    *top = top.mul(placed);
                }
            }
            "Do" => {
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                    continue;
                };
                let Some(&id) = xobjects.get(name) else {
                    continue;
                };
                if let Some(&index) = image_by_id.get(&id) {
                    // First placement wins: an XObject reused at several sizes
                    // has no single "effective" DPI.
                    if xobject_images[index].effective_dpi <= 0.0 {
                        let dpi = dpi_from_ctm(&xobject_images[index], ctm_stack.last().unwrap());
                        if dpi > 0.0 {
                            xobject_images[index].effective_dpi = dpi;
                        }
                    }
                } else if is_form(doc, id) && visited_forms.insert(id) {
                    let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else {
                        continue;
                    };
                    let form_resources = form_resources(doc, &stream.dict, resources);
                    let form_matrix = matrix_from_dict(&stream.dict);
                    walk_content(
                        doc,
                        id,
                        id,
                        &stream.content,
                        ctm_stack.last().unwrap().mul(form_matrix),
                        &form_resources,
                        visited_forms,
                        image_by_id,
                        xobject_images,
                        inline_images,
                        has_text,
                        inline_error,
                    );
                }
            }
            "Tj" | "TJ" => *has_text = true,
            _ => {}
        }
    }
}

/// Inventorise a `/Subtype /Image` stream with usable dimensions; `None` for
/// any other stream or a malformed image dictionary.
fn image_from_stream(id: ObjectId, stream: &Stream) -> Option<ImageXObject> {
    let dict = &stream.dict;
    if dict.get(b"Subtype").ok()?.as_name().ok()? != b"Image" {
        return None;
    }
    let width = positive_u32(dict.get(b"Width").ok()?).unwrap_or(0);
    let height = positive_u32(dict.get(b"Height").ok()?).unwrap_or(0);
    let bpc = dict
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .and_then(|v| u8::try_from(v).ok())
        .unwrap_or(8);
    let has_smask = matches!(dict.get(b"SMask"), Ok(Object::Reference(_)));

    Some(ImageXObject {
        obj_id: (id.0, id.1),
        pixels: (width as u64)
            .saturating_mul(height as u64)
            .min(u32::MAX as u64) as u32,
        width,
        height,
        filter: name_list(dict, b"Filter"),
        bpc,
        colorspace: first_name(dict, b"ColorSpace"),
        has_smask,
        effective_dpi: 0.0,
        inline: None,
    })
}

fn positive_u32(obj: &Object) -> Option<u32> {
    match obj {
        Object::Integer(v) => u32::try_from(*v).ok(),
        Object::Real(v) if *v > 0.0 => Some(*v as u32),
        _ => None,
    }
}

/// A single Name, or a comma-joined Filter array.
fn name_list(dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key) {
        Ok(Object::Name(name)) => String::from_utf8_lossy(name).into_owned(),
        Ok(Object::Array(array)) => array
            .iter()
            .filter_map(|o| o.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect::<Vec<_>>()
            .join(","),
        _ => String::new(),
    }
}

/// A Name, or the first Name of an array (e.g. `/ICCBased` in `[ /ICCBased 5 0 R ]`).
fn first_name(dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key) {
        Ok(Object::Name(name)) => String::from_utf8_lossy(name).into_owned(),
        Ok(Object::Array(array)) => array
            .iter()
            .find_map(|o| o.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn is_signature(obj: &Object) -> bool {
    let dict = match obj {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    };
    dict.and_then(|d| d.get(b"Type").ok())
        .and_then(|t| t.as_name().ok())
        .is_some_and(|name| name == b"Sig")
}

fn collect_xobjects(doc: &Document, resources: &Dictionary, out: &mut HashMap<Vec<u8>, ObjectId>) {
    let Ok(value) = resources.get(b"XObject") else {
        return;
    };
    let dict = match value {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_object(*id).and_then(Object::as_dict).ok(),
        _ => None,
    };
    if let Some(dict) = dict {
        for (name, value) in dict.iter() {
            if let Ok(id) = value.as_reference() {
                out.entry(name.clone()).or_insert(id);
            }
        }
    }
}

/// Byte span and decoded header of one `BI … EI` inline image.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InlineSpan {
    pub span_start: usize,
    pub span_end: usize,
    pub data_start: usize,
    pub data_end: usize,
    pub width: u32,
    pub height: u32,
    pub bpc: u8,
    pub color_space: Vec<u8>,
    pub filter: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum InlineScanError {
    /// The image form is valid PDF but outside this tier's scope.
    Unsupported(String),
    /// The bytes do not form a well-bounded `BI … EI` sequence.
    Malformed(String),
}

impl fmt::Display for InlineScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(f, "unsupported inline image: {reason}"),
            Self::Malformed(reason) => write!(f, "malformed inline image: {reason}"),
        }
    }
}

impl std::error::Error for InlineScanError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Word,
    Name,
    Literal,
    Hex,
    OpenDict,
    CloseDict,
    OpenArray,
    CloseArray,
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    text: &'a [u8],
    start: usize,
    end: usize,
    kind: TokenKind,
}

fn is_ws(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

fn is_delim(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Minimal PDF content lexer. It only needs to find keywords and names; strings
/// are consumed as single tokens so their contents cannot fake a `BI`/`EI`.
fn next_token(data: &[u8], from: usize) -> Option<Token<'_>> {
    let mut i = from;
    loop {
        while i < data.len() && is_ws(data[i]) {
            i += 1;
        }
        if i < data.len() && data[i] == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        break;
    }
    if i >= data.len() {
        return None;
    }
    let start = i;
    let kind = match data[i] {
        b'(' => {
            let mut depth = 1usize;
            i += 1;
            while i < data.len() && depth > 0 {
                match data[i] {
                    b'\\' => i = (i + 2).min(data.len()),
                    b'(' => {
                        depth += 1;
                        i += 1;
                    }
                    b')' => {
                        depth -= 1;
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            TokenKind::Literal
        }
        b'<' if data.get(i + 1) == Some(&b'<') => {
            i += 2;
            TokenKind::OpenDict
        }
        b'<' => {
            i += 1;
            while i < data.len() && data[i] != b'>' {
                i += 1;
            }
            if i < data.len() {
                i += 1;
            }
            TokenKind::Hex
        }
        b'>' if data.get(i + 1) == Some(&b'>') => {
            i += 2;
            TokenKind::CloseDict
        }
        b'[' => {
            i += 1;
            TokenKind::OpenArray
        }
        b']' => {
            i += 1;
            TokenKind::CloseArray
        }
        b'/' => {
            i += 1;
            while i < data.len() && !is_ws(data[i]) && !is_delim(data[i]) {
                i += 1;
            }
            TokenKind::Name
        }
        b')' | b'>' | b'{' | b'}' => {
            // Stray delimiters still have to advance the cursor: an empty
            // token would otherwise leave an untrusted stream looping forever.
            i += 1;
            TokenKind::Word
        }
        _ => {
            while i < data.len() && !is_ws(data[i]) && !is_delim(data[i]) {
                i += 1;
            }
            TokenKind::Word
        }
    };
    Some(Token {
        text: &data[start..i],
        start,
        end: i,
        kind,
    })
}

fn parse_u32(text: &[u8]) -> Option<u32> {
    std::str::from_utf8(text).ok()?.parse().ok()
}

pub(crate) fn inline_channels(color_space: &[u8]) -> usize {
    match color_space {
        b"DeviceGray" | b"Gray" => 1,
        b"DeviceCMYK" | b"CMYK" => 4,
        _ => 3,
    }
}

/// Number of uncompressed sample bytes implied by the inline image dictionary.
///
/// This is the crux of safe inline-image handling: the `EI` delimiter must never
/// be found by scanning raw bytes, because compressed (or even binary) data can
/// legitimately contain the two bytes `0x45 0x49`.
fn inline_sample_length(
    width: u32,
    height: u32,
    bpc: u8,
    channels: usize,
) -> Result<usize, InlineScanError> {
    if bpc != 8 {
        return Err(InlineScanError::Unsupported(format!(
            "bit depth {bpc} is not supported (only 8)"
        )));
    }
    let row = (width as usize)
        .checked_mul(channels)
        .ok_or_else(|| InlineScanError::Unsupported("inline image row length overflow".into()))?;
    let total = row
        .checked_mul(height as usize)
        .ok_or_else(|| InlineScanError::Unsupported("inline image sample count overflow".into()))?;
    if total > MAX_INLINE_SAMPLE_BYTES {
        return Err(InlineScanError::Unsupported(format!(
            "inline image needs {total} sample bytes, above the {MAX_INLINE_SAMPLE_BYTES} byte limit"
        )));
    }
    Ok(total)
}

/// Inflate an inline image's Flate data and return the exact compressed length.
///
/// The low-level decompressor is used so `total_in` counts only bytes actually
/// consumed from the stream, with no read-ahead past the zlib end marker.
pub(crate) fn flate_inline_data(
    content: &[u8],
    start: usize,
    expected: usize,
) -> Result<(usize, Vec<u8>), InlineScanError> {
    let mut decompressor = Decompress::new(true);
    let mut samples = vec![0u8; expected];
    let (mut in_pos, mut out_pos) = (0usize, 0usize);
    loop {
        let before_in = decompressor.total_in();
        let before_out = decompressor.total_out();
        let status = decompressor
            .decompress(
                &content[start + in_pos..],
                &mut samples[out_pos..],
                FlushDecompress::None,
            )
            .map_err(|e| InlineScanError::Malformed(format!("inline Flate stream: {e}")))?;
        in_pos += (decompressor.total_in() - before_in) as usize;
        out_pos += (decompressor.total_out() - before_out) as usize;
        match status {
            Status::StreamEnd => break,
            Status::Ok if out_pos == expected => break,
            Status::Ok if in_pos == 0 && out_pos == 0 => {
                return Err(InlineScanError::Malformed(
                    "inline Flate stream made no progress".into(),
                ));
            }
            Status::Ok => {}
            Status::BufError => {
                return Err(InlineScanError::Malformed(
                    "inline Flate stream is truncated".into(),
                ));
            }
        }
    }
    if out_pos != expected {
        return Err(InlineScanError::Malformed(format!(
            "inline Flate stream decoded {out_pos} bytes, expected {expected}"
        )));
    }
    Ok((start + in_pos, samples))
}

/// Find every inline image in one content stream.
pub(crate) fn scan_inline_images(content: &[u8]) -> Result<Vec<InlineSpan>, InlineScanError> {
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    while let Some(token) = next_token(content, cursor) {
        cursor = token.end;
        if token.kind != TokenKind::Word || token.text != b"BI" {
            continue;
        }

        let (mut width, mut height, mut bpc) = (None, None, None);
        let (mut color_space, mut filter) = (None, None);
        let mut unsupported = None;
        let mut after_id = None;
        let mut dict_cursor = token.end;
        while let Some(entry) = next_token(content, dict_cursor) {
            dict_cursor = entry.end;
            if entry.kind == TokenKind::Word && entry.text == b"ID" {
                after_id = Some(entry.end);
                break;
            }
            if entry.kind != TokenKind::Name {
                continue;
            }
            let value = next_token(content, dict_cursor);
            if let Some(value) = value {
                dict_cursor = value.end;
            }
            match entry.text {
                b"/W" | b"/Width" => width = value.and_then(|v| parse_u32(v.text)),
                b"/H" | b"/Height" => height = value.and_then(|v| parse_u32(v.text)),
                b"/BPC" | b"/BitsPerComponent" => {
                    bpc = value
                        .and_then(|v| parse_u32(v.text))
                        .and_then(|v| u8::try_from(v).ok())
                }
                b"/CS" | b"/ColorSpace" => match value {
                    Some(v) if v.kind == TokenKind::Name => {
                        color_space = Some(v.text[1..].to_vec());
                    }
                    _ => unsupported = Some("non-name /CS".to_string()),
                },
                b"/F" | b"/Filter" => match value {
                    Some(v) if v.kind == TokenKind::Name => {
                        filter = Some(v.text[1..].to_vec());
                    }
                    _ => unsupported = Some("non-name /F".to_string()),
                },
                b"/IM" | b"/ImageMask" | b"/D" | b"/Decode" | b"/DP" | b"/DecodeParms" => {
                    unsupported = Some(format!(
                        "/{} on an inline image",
                        String::from_utf8_lossy(&entry.text[1..])
                    ));
                }
                _ => {}
            }
        }
        let after_id = after_id.ok_or_else(|| {
            InlineScanError::Malformed("inline image dictionary has no ID operator".into())
        })?;
        if let Some(reason) = unsupported {
            return Err(InlineScanError::Unsupported(reason));
        }
        let width =
            width.ok_or_else(|| InlineScanError::Malformed("inline image has no /W".into()))?;
        let height =
            height.ok_or_else(|| InlineScanError::Malformed("inline image has no /H".into()))?;
        let bpc =
            bpc.ok_or_else(|| InlineScanError::Malformed("inline image has no /BPC".into()))?;
        let color_space = color_space
            .ok_or_else(|| InlineScanError::Malformed("inline image has no /CS".into()))?;
        if !matches!(
            color_space.as_slice(),
            b"DeviceGray" | b"Gray" | b"DeviceRGB" | b"RGB" | b"DeviceCMYK" | b"CMYK"
        ) {
            return Err(InlineScanError::Unsupported(format!(
                "inline image colour space {}",
                String::from_utf8_lossy(&color_space)
            )));
        }

        // The spec puts exactly one whitespace byte between `ID` and the data.
        if after_id >= content.len() || !is_ws(content[after_id]) {
            return Err(InlineScanError::Malformed(
                "ID is not followed by a whitespace byte".into(),
            ));
        }
        let data_start = after_id + 1;
        let expected = inline_sample_length(width, height, bpc, inline_channels(&color_space))?;
        let data_end = match filter.as_deref() {
            None => {
                let end = data_start.checked_add(expected).ok_or_else(|| {
                    InlineScanError::Malformed("inline image data offset overflow".into())
                })?;
                if end > content.len() {
                    return Err(InlineScanError::Malformed(
                        "inline image data extends past the content stream".into(),
                    ));
                }
                end
            }
            Some(b"FlateDecode") | Some(b"Fl") => {
                flate_inline_data(content, data_start, expected)?.0
            }
            Some(other) => {
                return Err(InlineScanError::Unsupported(format!(
                    "inline image filter {}",
                    String::from_utf8_lossy(other)
                )));
            }
        };

        // Only now that the length is known do we look for the terminator.
        let mut ei = data_end;
        if ei >= content.len() || !is_ws(content[ei]) {
            return Err(InlineScanError::Malformed(
                "inline image data is not followed by whitespace".into(),
            ));
        }
        while ei < content.len() && is_ws(content[ei]) {
            ei += 1;
        }
        if content.get(ei..ei + 2) != Some(b"EI")
            || (ei + 2 < content.len() && !is_ws(content[ei + 2]))
        {
            return Err(InlineScanError::Malformed(
                "inline image data is not followed by the EI operator".into(),
            ));
        }
        spans.push(InlineSpan {
            span_start: token.start,
            span_end: ei + 2,
            data_start,
            data_end,
            width,
            height,
            bpc,
            color_space,
            filter: filter.unwrap_or_default(),
        });
        cursor = ei + 2;
    }
    Ok(spans)
}

/// Replace `BI … EI` spans with equal-length whitespace so lopdf can parse the
/// remaining operators without trying (and failing) to decode inline images.
fn mask_inline_images(content: &[u8], spans: &[InlineSpan]) -> Vec<u8> {
    let mut masked = content.to_vec();
    for span in spans {
        masked[span.span_start..span.span_end].fill(b' ');
    }
    masked
}

/// PDF transformation matrix in row-vector form:
/// `(x, y) -> (a x + c y + e, b x + d y + f)`.
#[derive(Clone, Copy)]
struct Matrix {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Matrix {
    fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `self * operand` — the PDF `cm` concatenation order.
    fn mul(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.b * other.c,
            b: self.a * other.b + self.b * other.d,
            c: self.c * other.a + self.d * other.c,
            d: self.c * other.b + self.d * other.d,
            e: self.e * other.a + self.f * other.c + other.e,
            f: self.e * other.b + self.f * other.d + other.f,
        }
    }

    /// Length of the transformed unit square's x/y axes, in points.
    fn x_scale(self) -> f32 {
        self.a.hypot(self.b)
    }

    fn y_scale(self) -> f32 {
        self.c.hypot(self.d)
    }
}

fn matrix_from_operands(operands: &[Object]) -> Option<Matrix> {
    if operands.len() < 6 {
        return None;
    }
    let v: Vec<f32> = operands
        .iter()
        .take(6)
        .map(|o| o.as_float().ok())
        .collect::<Option<_>>()?;
    Some(Matrix {
        a: v[0],
        b: v[1],
        c: v[2],
        d: v[3],
        e: v[4],
        f: v[5],
    })
}

/// `dpi = pixels / (placement_pt / 72)`; use the horizontal scale when it is
/// non-degenerate, otherwise the vertical one.
fn dpi_from_ctm(image: &ImageXObject, ctm: &Matrix) -> f32 {
    let x = ctm.x_scale();
    let y = ctm.y_scale();
    let (pixels, points) = if x > f32::EPSILON {
        (image.width, x)
    } else if y > f32::EPSILON {
        (image.height, y)
    } else {
        return 0.0;
    };
    (pixels as f32 * 72.0 / points).abs()
}

/// Snapshot the CTM in force at the start of every inline image.
///
/// The `BI … EI` bytes are blanked before lopdf parses the operators, so the
/// parser emits no token at the image's position. Re-walk the same masked bytes
/// with the module lexer, tracking `q`/`Q`/`cm`, and record the current CTM
/// whenever a token crosses a span's `span_start`. An inline image paints into
/// the unit square, so this snapshot is its placement matrix — the same value
/// an image XObject gets at its `Do`.
fn inline_ctms(masked: &[u8], spans: &[InlineSpan], initial: Matrix) -> Vec<Matrix> {
    fn record(
        out: &mut Vec<Matrix>,
        next: &mut usize,
        stack: &[Matrix],
        spans: &[InlineSpan],
        at: usize,
    ) {
        while *next < spans.len() && spans[*next].span_start <= at {
            out.push(*stack.last().expect("empty CTM stack"));
            *next += 1;
        }
    }

    let mut out = Vec::with_capacity(spans.len());
    let mut next = 0usize;
    let mut stack = vec![initial];
    let mut cursor = 0usize;
    // PDF operands precede their operator; buffer numeric tokens until the
    // next operator (`cm` consumes the most recent six).
    let mut operands: Vec<f32> = Vec::new();
    while let Some(token) = next_token(masked, cursor) {
        cursor = token.end;
        record(&mut out, &mut next, &stack, spans, token.start);
        let number = if token.kind == TokenKind::Word {
            std::str::from_utf8(token.text)
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
        } else {
            None
        };
        if let Some(number) = number {
            operands.push(number);
            continue;
        }
        if token.kind == TokenKind::Word {
            match token.text {
                b"q" => stack.push(*stack.last().unwrap()),
                b"Q" => {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                }
                b"cm" if operands.len() >= 6 => {
                    let v = &operands[operands.len() - 6..];
                    let placed = Matrix {
                        a: v[0],
                        b: v[1],
                        c: v[2],
                        d: v[3],
                        e: v[4],
                        f: v[5],
                    };
                    let top = stack.last_mut().unwrap();
                    *top = top.mul(placed);
                }
                _ => {}
            }
        }
        operands.clear();
    }
    record(&mut out, &mut next, &stack, spans, masked.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    /// Minimal one-page PDF with a 200x100 image XObject and a custom content stream.
    fn synthetic_pdf(content: &[u8]) -> Vec<u8> {
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                String::from_utf8_lossy(content)
            )
            .into_bytes(),
            b"<< /Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length 2 >>\nstream\nxy\nendstream".to_vec(),
        ];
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

    #[test]
    fn finds_every_image_xobject_and_its_effective_dpi() {
        let doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.page_count, 12);
        assert!(!a.images.is_empty());
        assert!(a
            .images
            .iter()
            .all(|i| i.effective_dpi > 50.0 && i.effective_dpi < 1200.0));
        assert!(a.image_bytes > a.non_image_bytes);
    }

    #[test]
    fn inventories_every_image_xobject() {
        let doc = lopdf::Document::load(fixture("scanned.pdf")).unwrap();
        let a = analyse(&doc);
        assert_eq!(a.images.len(), 12);
        assert!(a
            .images
            .iter()
            .all(|i| (i.width, i.height) == (850, 1100) && i.pixels == 935_000));
        assert!(a.images.iter().all(|i| i.filter == "DCTDecode"
            && i.bpc == 8
            && i.colorspace == "DeviceRGB"
            && !i.has_smask));
        assert!(a.image_bytes > 2_000_000 && a.non_image_bytes < 10_000);
    }

    #[test]
    fn dpi_uses_placement_matrix_and_falls_back_only_without_one() {
        let placed = synthetic_pdf(b"q 144 0 0 72 0 0 cm /Im0 Do Q");
        let a = analyse(&lopdf::Document::load_mem(&placed).unwrap());
        assert_eq!(a.images.len(), 1);
        // 200px over 144pt and 100px over 72pt both give exactly 100 dpi.
        assert!((a.images[0].effective_dpi - 100.0).abs() < 0.01);

        let unplaced = synthetic_pdf(b"q Q");
        let a = analyse(&lopdf::Document::load_mem(&unplaced).unwrap());
        // No `Do`: 200px / 8.5in fallback, not the CTM's 100 dpi.
        assert!((a.images[0].effective_dpi - 200.0 / 8.5).abs() < 0.01);
    }

    #[test]
    fn detects_text_and_signatures() {
        assert!(analyse(&lopdf::Document::load(fixture("thesis.pdf")).unwrap()).has_text);
        assert!(analyse(&lopdf::Document::load(fixture("signed.pdf")).unwrap()).signed);
    }

    #[test]
    fn detects_encryption() {
        assert!(analyse(&lopdf::Document::load(fixture("encrypted.pdf")).unwrap()).encrypted);
    }
}
