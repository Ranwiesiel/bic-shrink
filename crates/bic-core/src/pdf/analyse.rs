//! Read-only PDF inventory: page count, image XObjects, text, signatures,
//! encryption. Nothing here rasterises or rewrites a page.

use std::collections::HashMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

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

    // Page content is walked once for both placement matrices and `Tj`/`TJ`.
    // Recursing into Form XObjects is Task 19's job.
    let mut has_text = false;
    for page_id in doc.page_iter() {
        let xobjects = page_xobjects(doc, page_id);
        let Ok(content) = doc
            .get_page_content(page_id)
            .and_then(|bytes| Content::decode(&bytes))
        else {
            continue;
        };

        // `q`/`Q` push and pop the CTM; `cm` post-multiplies it. An image is
        // painted into the unit square transformed by the CTM at its `Do`.
        let mut ctm_stack = vec![Matrix::identity()];
        for op in &content.operations {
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
                    let Some(&index) = image_by_id.get(&id) else {
                        continue;
                    };
                    // First placement wins: an XObject reused at several sizes
                    // has no single "effective" DPI.
                    if images[index].effective_dpi <= 0.0 {
                        let dpi = dpi_from_ctm(&images[index], ctm_stack.last().unwrap());
                        if dpi > 0.0 {
                            images[index].effective_dpi = dpi;
                        }
                    }
                }
                "Tj" | "TJ" => has_text = true,
                _ => {}
            }
        }
    }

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

/// Resolve `/XObject` resource names for a page, including inherited resources.
fn page_xobjects(doc: &Document, page_id: ObjectId) -> HashMap<Vec<u8>, ObjectId> {
    let mut map = HashMap::new();
    let (own, inherited_ids) = doc
        .get_page_resources(page_id)
        .unwrap_or((None, Vec::new()));
    if let Some(resources) = own {
        collect_xobjects(doc, resources, &mut map);
    }
    for id in inherited_ids {
        if let Ok(resources) = doc.get_object(id).and_then(Object::as_dict) {
            collect_xobjects(doc, resources, &mut map);
        }
    }
    map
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
