//! Checks that fetched bytes are an icon the chrome can draw.
//!
//! Servers often answer a missing icon with an HTML page and a 200. The chrome
//! hands the bytes to `NSImage`, so only formats it reads are kept, by their
//! magic bytes rather than the `Content-Type`.

/// Smallest PNG side worth showing. Smaller ones are spacers and trackers.
const MIN_PNG_SIDE: u32 = 16;

/// An image format the chrome draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// PNG.
    Png,
    /// Windows icon, often several sizes in one file.
    Ico,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
}

/// The format of `bytes`, if it is one the chrome draws and looks usable.
#[must_use]
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Format::Png
    } else if bytes.starts_with(&[0, 0, 1, 0]) && bytes.len() > 6 {
        Format::Ico
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Format::Jpeg
    } else if bytes.starts_with(b"GIF8") {
        Format::Gif
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Format::Webp
    } else {
        return None;
    };
    if format == Format::Png && png_size(bytes).is_none_or(|(w, h)| w.min(h) < MIN_PNG_SIDE) {
        return None;
    }
    Some(format)
}

/// Width and height from a PNG's header.
#[must_use]
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    // Signature (8), chunk length (4), "IHDR" (4), then width and height.
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0]);
        b
    }

    #[test]
    fn knows_icon_formats() {
        assert_eq!(sniff(&png(32, 32)), Some(Format::Png));
        assert_eq!(sniff(&[0, 0, 1, 0, 2, 0, 16]), Some(Format::Ico));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Format::Jpeg));
        assert_eq!(sniff(b"GIF89a.."), Some(Format::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(Format::Webp));
    }

    #[test]
    fn rejects_pages_and_tiny_pngs() {
        assert_eq!(sniff(b"<!doctype html><title>Not found</title>"), None);
        assert_eq!(sniff(b""), None);
        assert_eq!(sniff(&png(1, 1)), None);
        assert_eq!(sniff(&png(64, 8)), None);
        assert_eq!(png_size(&png(180, 120)), Some((180, 120)));
    }
}
