//! Just enough CBOR to read an attestation object and a COSE key.
//!
//! WebAuthn responses carry CBOR from the authenticator. The page's
//! `getPublicKey()` and `getAuthenticatorData()` need two fields out of it, so a
//! small reader beats a dependency.

/// One decoded CBOR item. Floats and simple values other than booleans and null
/// are kept as [`Value::Other`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Int(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Bool(bool),
    Null,
    Other,
}

impl Value {
    /// Looks up a map entry by key.
    pub(crate) fn get(&self, key: &Value) -> Option<&Value> {
        match self {
            Self::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub(crate) fn as_int(&self) -> Option<i128> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }
}

/// Nesting deeper than this is refused. Authenticator data is shallow.
const MAX_DEPTH: usize = 16;

/// Decodes one item from the start of `bytes`. Returns it and the bytes it used.
pub(crate) fn decode(bytes: &[u8]) -> Option<(Value, usize)> {
    let mut reader = Reader { bytes, pos: 0 };
    let value = reader.item(0)?;
    Some((value, reader.pos))
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn uint(&mut self, info: u8) -> Option<u64> {
        let n = match info {
            0..=23 => return Some(u64::from(info)),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            // Indefinite lengths never appear in authenticator output.
            _ => return None,
        };
        Some(
            self.take(n)?
                .iter()
                .fold(0u64, |acc, b| (acc << 8) | u64::from(*b)),
        )
    }

    fn len(&mut self, info: u8) -> Option<usize> {
        let len = usize::try_from(self.uint(info)?).ok()?;
        // Every element needs at least one byte, so this bounds allocations.
        (len <= self.bytes.len()).then_some(len)
    }

    fn item(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let head = *self.take(1)?.first()?;
        let (major, info) = (head >> 5, head & 0x1f);
        Some(match major {
            0 => Value::Int(i128::from(self.uint(info)?)),
            1 => Value::Int(-1 - i128::from(self.uint(info)?)),
            2 => {
                let len = self.len(info)?;
                Value::Bytes(self.take(len)?.to_vec())
            }
            3 => {
                let len = self.len(info)?;
                Value::Text(String::from_utf8(self.take(len)?.to_vec()).ok()?)
            }
            4 => {
                let len = self.len(info)?;
                let items = (0..len)
                    .map(|_| self.item(depth + 1))
                    .collect::<Option<_>>()?;
                Value::Array(items)
            }
            5 => {
                let len = self.len(info)?;
                let entries = (0..len)
                    .map(|_| Some((self.item(depth + 1)?, self.item(depth + 1)?)))
                    .collect::<Option<_>>()?;
                Value::Map(entries)
            }
            // A tag: keep the tagged item, drop the tag.
            6 => {
                self.uint(info)?;
                self.item(depth + 1)?
            }
            _ => match info {
                20 => Value::Bool(false),
                21 => Value::Bool(true),
                22 => Value::Null,
                0..=23 => Value::Other,
                24..=27 => {
                    self.uint(info)?;
                    Value::Other
                }
                _ => return None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_maps_ints_bytes_and_text() {
        // {"fmt": "none", 3: -7, "b": h'0102', "t": true}
        let bytes = [
            0xa4, 0x63, b'f', b'm', b't', 0x64, b'n', b'o', b'n', b'e', 0x03, 0x26, 0x61, b'b',
            0x42, 1, 2, 0x61, b't', 0xf5,
        ];
        let (value, used) = decode(&bytes).unwrap();
        assert_eq!(used, bytes.len());
        assert_eq!(
            value.get(&Value::Text("fmt".into())),
            Some(&Value::Text("none".into()))
        );
        assert_eq!(value.get(&Value::Int(3)).and_then(Value::as_int), Some(-7));
        assert_eq!(
            value
                .get(&Value::Text("b".into()))
                .and_then(Value::as_bytes),
            Some(&[1u8, 2][..])
        );
        assert_eq!(
            value.get(&Value::Text("t".into())),
            Some(&Value::Bool(true))
        );
    }

    #[test]
    fn stops_after_one_item() {
        let (value, used) = decode(&[0x18, 0x64, 0xff, 0xff]).unwrap();
        assert_eq!((value, used), (Value::Int(100), 2));
    }

    #[test]
    fn refuses_truncated_and_hostile_input() {
        assert!(decode(&[]).is_none());
        assert!(decode(&[0x42, 1]).is_none());
        // A byte string claiming 2^32 bytes.
        assert!(decode(&[0x5a, 0xff, 0xff, 0xff, 0xff]).is_none());
        // Indefinite length.
        assert!(decode(&[0x9f, 0x01, 0xff]).is_none());
        // Deep nesting.
        assert!(decode(&[0x81; 64]).is_none());
    }
}
