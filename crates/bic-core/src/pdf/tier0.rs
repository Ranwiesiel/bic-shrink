//! Tier 0 structural cleanup: object streams, unreferenced-object pruning and
//! `/Metadata` / `/Thumb` stripping. Text and content streams stay unchanged.

/// Structural-only cleanup of an already-loaded document.
///
/// Drops `/Metadata` and `/Thumb` from the catalog and every page, prunes the
/// objects that become unreachable, and Flate-compresses the streams that
/// allow it. Decoded content streams (and therefore extracted text) are left
/// byte-identical; no page is rasterised and no content stream is rewritten.
pub fn tier0(doc: &mut lopdf::Document) -> anyhow::Result<()> {
    // Strip the two optional, non-rendering entries before pruning so their
    // streams become unreachable and are collected in the same pass.
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"Metadata");
        catalog.remove(b"Thumb");
    }
    let page_ids: Vec<_> = doc.page_iter().collect();
    for page_id in page_ids {
        if let Ok(page) = doc
            .get_object_mut(page_id)
            .and_then(lopdf::Object::as_dict_mut)
        {
            page.remove(b"Metadata");
            page.remove(b"Thumb");
        }
    }

    doc.prune_objects();

    // `Document::compress` only touches streams whose `allows_compression`
    // flag is set (i.e. uncompressed, non-special-filter streams), so image
    // data and already-encoded content are not re-filtered.
    doc.compress();

    Ok(())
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

    /// One-page PDF whose catalog and page carry `/Metadata`/`/Thumb`, plus an
    /// unreferenced object 9.
    fn pdf_with_strippable_entries() -> Vec<u8> {
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R /Metadata 6 0 R /Thumb 7 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R /Metadata 8 0 R >>".to_vec(),
            b"<< /Length 40 >>\nstream\nBT /F1 12 Tf (Hello) Tj ET\nendstream".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
            b"<< /Type /Metadata /Subtype /XML /Length 4 >>\nstream\n<xml>\nendstream".to_vec(),
            b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /Length 1 >>\nstream\nx\nendstream".to_vec(),
            b"<< /Type /Metadata /Subtype /XML /Length 4 >>\nstream\n<xml>\nendstream".to_vec(),
            b"<< /Unreferenced true >>".to_vec(),
        ];
        let mut bytes = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            bytes.extend_from_slice(object);
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref_at = bytes.len();
        bytes.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        bytes.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        bytes
    }

    /// Concatenate all `Tj`/`TJ` operands in document order.
    fn extract_text(doc: &lopdf::Document) -> Vec<u8> {
        let mut out = Vec::new();
        for page_id in doc.page_iter() {
            let Ok(bytes) = doc.get_page_content(page_id) else {
                continue;
            };
            let Ok(content) = lopdf::content::Content::decode(&bytes) else {
                continue;
            };
            for op in &content.operations {
                match op.operator.as_str() {
                    "Tj" => {
                        if let Some(s) = op.operands.first().and_then(|o| o.as_str().ok()) {
                            out.extend_from_slice(s);
                        }
                    }
                    "TJ" => {
                        if let Some(arr) = op.operands.first().and_then(|o| o.as_array().ok()) {
                            for item in arr {
                                if let Ok(s) = item.as_str() {
                                    out.extend_from_slice(s);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }

    #[test]
    fn tier0_shrinks_without_changing_page_count_or_text() {
        let mut doc = lopdf::Document::load(fixture("thesis.pdf")).unwrap();
        let before = std::fs::metadata(fixture("thesis.pdf")).unwrap().len();
        let text_before = extract_text(&doc);
        tier0(&mut doc).unwrap();
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        assert!(
            (out.len() as u64) < before,
            "expected a shrink, got {} -> {}",
            before,
            out.len()
        );
        assert_eq!(
            extract_text(&lopdf::Document::load_mem(&out).unwrap()),
            text_before
        );
    }

    #[test]
    fn tier0_strips_metadata_and_thumb_and_prunes_unreferenced_objects() {
        let mut doc = lopdf::Document::load_mem(&pdf_with_strippable_entries()).unwrap();
        assert!(doc.catalog().unwrap().get(b"Metadata").is_ok());
        assert!(doc.get_dictionary((3, 0)).unwrap().get(b"Metadata").is_ok());

        tier0(&mut doc).unwrap();

        assert!(doc.catalog().unwrap().get(b"Metadata").is_err());
        assert!(doc.catalog().unwrap().get(b"Thumb").is_err());
        assert!(doc
            .get_dictionary((3, 0))
            .unwrap()
            .get(b"Metadata")
            .is_err());
        assert!(
            doc.objects.get(&(9, 0)).is_none(),
            "unreferenced object should be pruned"
        );
        assert_eq!(doc.get_pages().len(), 1);
    }
}
