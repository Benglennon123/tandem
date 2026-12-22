//! Pictures the fixture server makes from a seed, so a page can load its images
//! over HTTP as real pages do.
//!
//! The fixtures' own pictures are drawn on a canvas and shown through `toBlob`, so
//! their bytes are blobs that the browser process holds. Few real pages do that.
//! With `?served=1` a page asks `/__picture?seed=1&w=480&h=270` for each one
//! instead. They are uncompressed BMP files, so no encoder is needed.

/// The longest side a picture may have.
const MAX_SIDE: u32 = 4096;

/// The BMP a `/__picture?seed=..&w=..&h=..` request asks for.
pub fn requested(path: &str) -> Option<Vec<u8>> {
    let query = path.strip_prefix("/__picture?")?;
    let number = |key: &str| -> Option<u32> {
        query
            .split('&')
            .find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == key))
            .and_then(|(_, v)| v.parse().ok())
    };
    let (w, h) = (number("w")?, number("h")?);
    let sides = 1..=MAX_SIDE;
    (sides.contains(&w) && sides.contains(&h)).then(|| bmp(number("seed").unwrap_or(0), w, h))
}

/// A 24 bit BMP of `w` by `h`: a colored gradient with noise from `seed`.
fn bmp(seed: u32, w: u32, h: u32) -> Vec<u8> {
    const HEADER: u32 = 54;
    let row = (w * 3).next_multiple_of(4);
    let size = HEADER + row * h;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"BM");
    out.extend(size.to_le_bytes());
    out.extend([0; 4]);
    out.extend(HEADER.to_le_bytes());
    // The info header: its size, the sides, one plane of 24 bits, no compression.
    out.extend(40u32.to_le_bytes());
    out.extend(w.to_le_bytes());
    out.extend(h.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0; 24]);
    let tint = seed.wrapping_mul(0x9e37_79b9).to_le_bytes();
    let mut noise = seed | 1;
    for y in 0..h {
        for x in 0..w {
            // xorshift32, plenty for a picture that must not be flat.
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let [grain, ..] = noise.to_le_bytes();
            let [across, ..] = (x * 255 / w).to_le_bytes();
            let [down, ..] = (y * 255 / h).to_le_bytes();
            out.push(tint[0] ^ across ^ (grain & 31));
            out.push(tint[1] ^ down ^ (grain >> 3));
            out.push(tint[2] ^ (across / 2 + down / 2));
        }
        out.resize(out.len() + (row - w * 3) as usize, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_whole_bmp_and_follows_its_seed() {
        let one = requested("/__picture?seed=1&w=5&h=3");
        // Rows of 15 bytes pad to 16.
        assert_eq!(one.as_ref().map(Vec::len), Some(54 + 16 * 3));
        assert!(one.as_ref().is_some_and(|b| b.starts_with(b"BM")));
        assert_eq!(one, requested("/__picture?w=5&h=3&seed=1"));
        assert_ne!(one, requested("/__picture?seed=2&w=5&h=3"));
    }

    #[test]
    fn sizes_that_make_no_picture_are_refused() {
        assert_eq!(requested("/__picture?seed=1&w=0&h=3"), None);
        assert_eq!(requested("/__picture?seed=1&w=9999&h=3"), None);
        assert_eq!(requested("/__picture?seed=1&w=5"), None);
        assert_eq!(requested("/photos.html?w=5&h=3"), None);
    }
}
