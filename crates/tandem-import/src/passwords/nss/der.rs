//! Just enough DER to read NSS's encrypted values: definite lengths, and the four
//! types NSS writes there. Pure.

/// SEQUENCE.
const SEQUENCE: u8 = 0x30;
/// OCTET STRING.
const OCTETS: u8 = 0x04;
/// OBJECT IDENTIFIER.
const OID: u8 = 0x06;
/// INTEGER.
const INTEGER: u8 = 0x02;

/// Reads DER values one after another from a slice.
pub(super) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// A reader over `bytes`.
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    /// The next value's contents if its tag is `tag`. `None` for another tag, an
    /// indefinite length or a length past the end.
    fn read(&mut self, tag: u8) -> Option<&'a [u8]> {
        let (&found, rest) = self.0.split_first()?;
        if found != tag {
            return None;
        }
        let (&first, rest) = rest.split_first()?;
        let (len, rest) = if first < 0x80 {
            (usize::from(first), rest)
        } else {
            let count = usize::from(first & 0x7f);
            if count == 0 || count > 4 || rest.len() < count {
                return None;
            }
            let (digits, rest) = rest.split_at(count);
            let len = digits
                .iter()
                .fold(0usize, |len, d| (len << 8) | usize::from(*d));
            (len, rest)
        };
        if rest.len() < len {
            return None;
        }
        let (value, rest) = rest.split_at(len);
        self.0 = rest;
        Some(value)
    }

    /// The next value, a SEQUENCE, as a reader over what it holds.
    pub(super) fn sequence(&mut self) -> Option<Reader<'a>> {
        self.read(SEQUENCE).map(Reader)
    }

    /// The next value, an OCTET STRING.
    pub(super) fn octets(&mut self) -> Option<&'a [u8]> {
        self.read(OCTETS)
    }

    /// The next value, an OBJECT IDENTIFIER, as its encoded bytes.
    pub(super) fn oid(&mut self) -> Option<&'a [u8]> {
        self.read(OID)
    }

    /// The next value, a small non-negative INTEGER.
    pub(super) fn integer(&mut self) -> Option<u32> {
        let digits = self.read(INTEGER)?;
        let digits = match digits {
            [0, rest @ ..] if !rest.is_empty() => rest,
            digits => digits,
        };
        if digits.is_empty() || digits.len() > 4 || digits[0] & 0x80 != 0 && digits.len() == 4 {
            return None;
        }
        Some(digits.iter().fold(0u32, |n, d| (n << 8) | u32::from(*d)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_values_in_order() {
        // SEQUENCE { OID 1.2.840.113549.3.7, OCTET STRING 01 02 }, INTEGER 10000
        let der = [
            0x30, 0x0e, 0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07, 0x04, 0x02,
            0x01, 0x02, 0x02, 0x02, 0x27, 0x10,
        ];
        let mut all = Reader::new(&der);
        let mut seq = all.sequence().unwrap_or_else(|| panic!("no sequence"));
        assert_eq!(
            seq.oid(),
            Some(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07][..])
        );
        assert_eq!(seq.octets(), Some(&[1, 2][..]));
        assert!(seq.octets().is_none());
        assert_eq!(all.integer(), Some(10_000));
        assert!(all.integer().is_none());
    }

    #[test]
    fn reads_long_lengths() {
        let mut der = vec![0x04, 0x81, 0x90];
        der.extend([7u8; 0x90]);
        assert_eq!(Reader::new(&der).octets().map(<[u8]>::len), Some(0x90));
        let mut der = vec![0x04, 0x82, 0x01, 0x00];
        der.extend([7u8; 0x100]);
        assert_eq!(Reader::new(&der).octets().map(<[u8]>::len), Some(0x100));
    }

    #[test]
    fn refuses_what_it_cannot_trust() {
        // Another tag, a length past the end, an indefinite length, nothing at all.
        assert!(Reader::new(&[0x04, 0x01, 0xff]).sequence().is_none());
        assert!(Reader::new(&[0x04, 0x05, 0xff]).octets().is_none());
        assert!(Reader::new(&[0x30, 0x80, 0x00, 0x00]).sequence().is_none());
        assert!(Reader::new(&[0x04, 0x85, 1, 1, 1, 1, 1]).octets().is_none());
        assert!(Reader::new(&[]).octets().is_none());
        assert!(Reader::new(&[0x04]).octets().is_none());
        // A negative or oversized integer.
        assert!(Reader::new(&[0x02, 0x01, 0x80]).integer().is_some());
        assert!(
            Reader::new(&[0x02, 0x05, 1, 0, 0, 0, 0])
                .integer()
                .is_none()
        );
        assert!(Reader::new(&[0x02, 0x00]).integer().is_none());
        assert_eq!(Reader::new(&[0x02, 0x02, 0x00, 0x80]).integer(), Some(128));
    }
}
