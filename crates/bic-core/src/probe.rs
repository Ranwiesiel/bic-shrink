use std::io::Cursor;
use std::path::Path;

/// Format identified by magic bytes only — extensions are never consulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Jpeg,
    Png,
    WebP,
    Pdf,
    Unsupported,
}

/// Cheap metadata read: no pixel decode and no format conversion.
#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    pub pages: Option<u32>,
    pub encrypted: bool,
    pub signed: bool,
    pub animated: bool,
    pub exif_make: Option<String>,
    pub byte_len: u64,
}

pub fn sniff(bytes: &[u8]) -> Kind {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Kind::Jpeg
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Kind::Png
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Kind::WebP
    } else if bytes.starts_with(b"%PDF-") {
        Kind::Pdf
    } else {
        Kind::Unsupported
    }
}

pub fn probe(path: &Path) -> anyhow::Result<Probe> {
    probe_bytes(&std::fs::read(path)?)
}

pub fn probe_bytes(bytes: &[u8]) -> anyhow::Result<Probe> {
    let kind = sniff(bytes);
    let mut probe = Probe {
        kind,
        byte_len: bytes.len() as u64,
        ..Default::default()
    };

    match kind {
        Kind::Jpeg | Kind::Png | Kind::WebP => {
            let (width, height) = image::ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()?
                .into_dimensions()?;
            probe.width = width;
            probe.height = height;
        }
        Kind::Pdf => {
            // Sniffing must stay tolerant: a truncated PDF is still a PDF,
            // and exec.rs reports it through the normal failure path.
            if let Ok(doc) = lopdf::Document::load_mem(bytes) {
                let pdf = crate::pdf::analyse::analyse(&doc);
                probe.pages = Some(pdf.page_count);
                probe.encrypted = pdf.encrypted;
                probe.signed = pdf.signed;
            }
        }
        Kind::Unsupported => {}
    }

    probe.animated = match kind {
        Kind::Png => png_animated(bytes),
        Kind::WebP => webp_animated(bytes),
        _ => false,
    };

    if matches!(kind, Kind::Jpeg | Kind::WebP) {
        probe.exif_make = exif_make(bytes);
    }

    Ok(probe)
}

/// Walk the RIFF chunk table starting at byte 12 (after `RIFF`/size/`WEBP`).
/// Each chunk is `FourCC(4) | size(4 LE) | payload | pad-to-even`. Only a
/// *chunk header* named `ANIM` means animated; an `ANIM` byte sequence inside a
/// payload is just image data and must not refuse a static file.
fn webp_animated(bytes: &[u8]) -> bool {
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        if &bytes[pos..pos + 4] == b"ANIM" {
            return true;
        }
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let Some(next) = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(size))
            .and_then(|p| p.checked_add(size % 2))
        else {
            return false;
        };
        if next <= pos || next > bytes.len() {
            return false;
        }
        pos = next;
    }
    false
}

/// Walk the PNG chunk table starting at byte 8 (after the 8-byte signature).
/// Each chunk is `length(4 BE) | type(4) | payload | CRC(4)`. Only a chunk
/// header named `acTL` marks an APNG.
fn png_animated(bytes: &[u8]) -> bool {
    let mut pos = 8usize;
    while pos + 8 <= bytes.len() {
        if &bytes[pos + 4..pos + 8] == b"acTL" {
            return true;
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let Some(next) = pos.checked_add(12).and_then(|p| p.checked_add(len)) else {
            return false;
        };
        if next <= pos || next > bytes.len() {
            return false;
        }
        pos = next;
    }
    false
}

fn exif_make(bytes: &[u8]) -> Option<String> {
    let exif = exif::Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()?;
    let field = exif.get_field(exif::Tag::Make, exif::In::PRIMARY)?;
    match field.value {
        exif::Value::Ascii(ref values) => values
            .first()
            .and_then(|value| std::str::from_utf8(value).ok())
            .map(|make| make.trim_end_matches('\0').to_string()),
        _ => Some(field.display_value().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_by_magic_bytes_not_extension() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Kind::Jpeg);
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n"), Kind::Png);
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBP"), Kind::WebP);
        assert_eq!(sniff(b"%PDF-1.7"), Kind::Pdf);
        assert_eq!(sniff(b"PK\x03\x04"), Kind::Unsupported);
    }

    #[test]
    fn png_probe_reports_dimensions() {
        let p = probe_bytes(include_bytes!("../tests/fixtures/tiny.png")).unwrap();
        assert_eq!(p.kind, Kind::Png);
        assert_eq!((p.width, p.height), (4, 4));
        assert!(!p.animated);
    }

    #[test]
    fn webp_probe_detects_animation() {
        let p = probe_bytes(include_bytes!("../tests/fixtures/anim.webp")).unwrap();
        assert!(p.animated);
    }

    #[test]
    fn static_webp_is_not_animated_and_has_dimensions() {
        // A real single-frame WebP from libwebp, with no ANIM/ANMF chunks.
        let rgb = crate::policy::Rgb8Image {
            w: 16,
            h: 16,
            data: vec![128; 16 * 16 * 3],
        };
        let static_webp = crate::image::webp::encode_webp(&rgb, 80, 4).unwrap();
        let p = probe_bytes(&static_webp).unwrap();
        assert_eq!(p.kind, Kind::WebP);
        assert_eq!((p.width, p.height), (16, 16));
        assert!(!p.animated, "a static WebP must not be refused");
    }

    #[test]
    fn anim_bytes_inside_a_chunk_payload_are_not_a_chunk_header() {
        // Old detection used a raw `windows(4)` scan: this file has `ANIM` in a
        // *payload* and used to be reported animated. The chunk-table walk must
        // only look at FourCC headers.
        let mut fake = b"RIFF".to_vec();
        fake.extend_from_slice(&16u32.to_le_bytes());
        fake.extend_from_slice(b"WEBP");
        fake.extend_from_slice(b"VP8 ");
        fake.extend_from_slice(&4u32.to_le_bytes());
        fake.extend_from_slice(b"ANIM"); // payload, not a chunk name
        assert!(!webp_animated(&fake));

        // A genuine (minimal) ANIM chunk header is still detected.
        let mut anim = b"RIFF".to_vec();
        anim.extend_from_slice(&12u32.to_le_bytes());
        anim.extend_from_slice(b"WEBP");
        anim.extend_from_slice(b"ANIM");
        anim.extend_from_slice(&0u32.to_le_bytes());
        assert!(webp_animated(&anim));

        // Same rule for PNG: `acTL` in an IHDR-sized payload is not an APNG.
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&4u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(b"acTL");
        png.extend_from_slice(&[0u8; 4]);
        assert!(!png_animated(&png));

        let mut apng = b"\x89PNG\r\n\x1a\n".to_vec();
        apng.extend_from_slice(&0u32.to_be_bytes());
        apng.extend_from_slice(b"acTL");
        apng.extend_from_slice(&[0u8; 4]);
        assert!(png_animated(&apng));
    }

    #[test]
    fn pdf_probe_reports_pages_encryption_and_signature() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures");

        let scanned = probe_bytes(&std::fs::read(dir.join("scanned.pdf")).unwrap()).unwrap();
        assert_eq!(scanned.kind, Kind::Pdf);
        assert_eq!(scanned.pages, Some(12));
        assert!(!scanned.encrypted);
        assert!(!scanned.signed);

        let signed = probe_bytes(&std::fs::read(dir.join("signed.pdf")).unwrap()).unwrap();
        assert!(signed.signed);

        let encrypted = probe_bytes(&std::fs::read(dir.join("encrypted.pdf")).unwrap()).unwrap();
        assert_eq!(encrypted.pages, Some(1));
        assert!(encrypted.encrypted);

        // A malformed PDF must not make probing fail outright.
        let broken = probe_bytes(b"%PDF-1.7 garbage").unwrap();
        assert_eq!(broken.kind, Kind::Pdf);
        assert_eq!(broken.pages, None);
    }
}
