//! The wire between a docked DevTools frontend and its page: the WebSocket the
//! frontend speaks, and the message IDs that keep its calls apart from tandem's own.
//!
//! The frontend is Chromium's own DevTools page, loaded with `?ws=` so it talks to
//! tandem over a WebSocket on 127.0.0.1. tandem passes its messages on through the
//! page's one in-process DevTools channel, which agents and the password manager share.
//! The frontend's call IDs move up by [`FRONTEND_IDS`] on the way in, and only replies
//! in that range go back to it, moved down again. Events go to everyone.
//!
//! Pure: no I/O, no CEF. See `crate::devtools_bridge` for the sockets.

use base64::Engine as _;
use sha1::{Digest, Sha1};

/// Where the frontend's call IDs start on the page's channel. tandem's own calls
/// count up from 1 and never get near it.
pub(crate) const FRONTEND_IDS: i64 = 1_000_000_000;

/// The origin of Chromium's DevTools page. Any other origin is refused.
pub(crate) const FRONTEND_ORIGIN: &str = "devtools://devtools";

/// The most a request head may take, in bytes.
pub(crate) const MAX_HEAD: usize = 8 * 1024;

/// The most one message may take, in bytes. A heap snapshot chunk is far smaller.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;

/// Fixed by RFC 6455 for the accept key.
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// A WebSocket upgrade request, as far as tandem needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upgrade {
    /// The path asked for, with its leading slash.
    pub path: String,
    /// The `Origin` header, if sent.
    pub origin: Option<String>,
    /// The `Sec-WebSocket-Key` header.
    pub key: String,
}

/// Reads a WebSocket upgrade from a request head, up to and without the blank line.
/// `None` for anything else.
pub(crate) fn parse_upgrade(head: &str) -> Option<Upgrade> {
    let mut lines = head.split("\r\n");
    let mut request = lines.next()?.split(' ');
    if request.next()? != "GET" {
        return None;
    }
    let path = request.next()?.to_owned();
    if !path.starts_with('/') {
        return None;
    }
    let (mut origin, mut key, mut upgrade) = (None, None, false);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "origin" => origin = Some(value.to_owned()),
            "sec-websocket-key" => key = Some(value.to_owned()),
            "upgrade" => upgrade = value.eq_ignore_ascii_case("websocket"),
            _ => {}
        }
    }
    let key = key.filter(|k| !k.is_empty())?;
    upgrade.then_some(Upgrade { path, origin, key })
}

/// The `101 Switching Protocols` answer to an upgrade with `key`.
pub(crate) fn accept_response(key: &str) -> String {
    let digest = Sha1::digest(format!("{key}{WS_GUID}").as_bytes());
    let accept = base64::engine::general_purpose::STANDARD.encode(digest);
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    )
}

/// The answer to a request tandem refuses.
pub(crate) const REFUSED: &str =
    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// A whole message from the frontend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Frame {
    /// A text message: one DevTools protocol message.
    Text(Vec<u8>),
    /// A ping, to answer with a pong carrying the same bytes.
    Ping(Vec<u8>),
    /// The frontend is closing.
    Close,
}

/// Why a stream from the frontend cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WireError {
    /// A client frame must be masked.
    Unmasked,
    /// A message larger than tandem takes.
    TooLarge,
    /// A frame the protocol does not allow here.
    Bad,
}

const OP_CONTINUATION: u8 = 0;
const OP_TEXT: u8 = 1;
const OP_BINARY: u8 = 2;
const OP_CLOSE: u8 = 8;
const OP_PING: u8 = 9;
const OP_PONG: u8 = 10;

/// Reads frames from the frontend as bytes arrive, joining fragmented messages.
#[derive(Debug, Default)]
pub(crate) struct Decoder {
    buf: Vec<u8>,
    /// A fragmented message so far.
    partial: Option<Vec<u8>>,
}

impl Decoder {
    /// Takes more bytes and returns every message they complete.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>, WireError> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some((fin, opcode, payload, used)) = next_frame(&self.buf)? {
            self.buf.drain(..used);
            match opcode {
                OP_TEXT | OP_BINARY if fin => out.push(Frame::Text(payload)),
                OP_TEXT | OP_BINARY => {
                    if self.partial.is_some() {
                        return Err(WireError::Bad);
                    }
                    self.partial = Some(payload);
                }
                OP_CONTINUATION => {
                    let partial = self.partial.as_mut().ok_or(WireError::Bad)?;
                    partial.extend_from_slice(&payload);
                    if partial.len() > MAX_MESSAGE {
                        return Err(WireError::TooLarge);
                    }
                    if fin {
                        out.extend(self.partial.take().map(Frame::Text));
                    }
                }
                OP_CLOSE => out.push(Frame::Close),
                OP_PING => out.push(Frame::Ping(payload)),
                OP_PONG => {}
                _ => return Err(WireError::Bad),
            }
        }
        Ok(out)
    }
}

/// One raw frame: whether it is final, its opcode, its unmasked payload and how
/// many bytes it took.
type RawFrame = (bool, u8, Vec<u8>, usize);

/// One frame from the front of `buf`. `None` until all of it has arrived.
fn next_frame(buf: &[u8]) -> Result<Option<RawFrame>, WireError> {
    let [first, second, ..] = *buf else {
        return Ok(None);
    };
    let fin = first & 0x80 != 0;
    let opcode = first & 0x0f;
    if second & 0x80 == 0 {
        return Err(WireError::Unmasked);
    }
    let (len, mut at) = match second & 0x7f {
        126 => {
            let Some(b) = buf.get(2..4) else {
                return Ok(None);
            };
            (u64::from(u16::from_be_bytes([b[0], b[1]])), 4)
        }
        127 => {
            let Some(b) = buf.get(2..10) else {
                return Ok(None);
            };
            let mut n = [0; 8];
            n.copy_from_slice(b);
            (u64::from_be_bytes(n), 10)
        }
        n => (u64::from(n), 2),
    };
    let len = usize::try_from(len).map_err(|_| WireError::TooLarge)?;
    if len > MAX_MESSAGE {
        return Err(WireError::TooLarge);
    }
    let Some(mask) = buf.get(at..at + 4) else {
        return Ok(None);
    };
    let mask = [mask[0], mask[1], mask[2], mask[3]];
    at += 4;
    let Some(data) = buf.get(at..at + len) else {
        return Ok(None);
    };
    let payload = data
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ mask[i % 4])
        .collect();
    Ok(Some((fin, opcode, payload, at + len)))
}

/// A text message to the frontend, as one unmasked frame.
pub(crate) fn text_frame(payload: &[u8]) -> Vec<u8> {
    frame(OP_TEXT, payload)
}

/// A pong answering a ping that carried `payload`.
pub(crate) fn pong_frame(payload: &[u8]) -> Vec<u8> {
    frame(OP_PONG, payload)
}

/// A close frame, ending the connection.
pub(crate) fn close_frame() -> Vec<u8> {
    frame(OP_CLOSE, &[])
}

fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | opcode);
    let len = payload.len();
    if len < 126 {
        // Checked just above: it fits in seven bits.
        #[allow(clippy::cast_possible_truncation)]
        out.push(len as u8);
    } else if let Ok(short) = u16::try_from(len) {
        out.push(126);
        out.extend_from_slice(&short.to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// A call from the frontend, ready for the page's channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Call {
    /// The message, its ID moved into the frontend's range.
    pub bytes: Vec<u8>,
    /// The frontend's own ID for it.
    pub id: i64,
    /// The protocol method it calls.
    pub method: String,
    /// The frame session it is for, or `None` for the page.
    pub session: Option<String>,
}

/// A message from the frontend, for the page's channel: its call ID moved into the
/// frontend's range. `None` for anything that is not a call with an ID.
pub(crate) fn to_page(message: &[u8]) -> Option<Call> {
    let mut value: serde_json::Value = serde_json::from_slice(message).ok()?;
    let id = value.get("id")?.as_i64()?;
    if !(0..FRONTEND_IDS).contains(&id) {
        return None;
    }
    let method = value.get("method")?.as_str()?.to_owned();
    let session = value
        .get("sessionId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    value["id"] = (id + FRONTEND_IDS).into();
    let bytes = serde_json::to_vec(&value).ok()?;
    Some(Call {
        bytes,
        id,
        method,
        session,
    })
}

/// The ID of a reply from the page's channel, as sent. `None` for an event.
pub(crate) fn reply_id(message: &[u8]) -> Option<i64> {
    if let Some(rest) = message.strip_prefix(REPLY_PREFIX) {
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        return std::str::from_utf8(&rest[..digits]).ok()?.parse().ok();
    }
    #[derive(serde::Deserialize)]
    struct Head {
        id: Option<i64>,
    }
    serde_json::from_slice::<Head>(message).ok()?.id
}

/// How Chromium starts a reply: its ID first.
const REPLY_PREFIX: &[u8] = b"{\"id\":";

/// A message from the page's channel, for the frontend. Events pass unchanged.
/// Replies to the frontend's calls come back with their own ID. `None` for replies
/// to anyone else's.
pub(crate) fn to_frontend(message: &[u8]) -> Option<Vec<u8>> {
    // Chromium writes a reply's ID first. Read it there without parsing the whole
    // message, which may be megabytes.
    const PREFIX: &[u8] = REPLY_PREFIX;
    if let Some(rest) = message.strip_prefix(PREFIX) {
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let id: i64 = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
        let own = id.checked_sub(FRONTEND_IDS).filter(|id| *id >= 0)?;
        let mut out = Vec::with_capacity(message.len());
        out.extend_from_slice(PREFIX);
        out.extend_from_slice(own.to_string().as_bytes());
        out.extend_from_slice(&rest[digits..]);
        return Some(out);
    }
    #[derive(serde::Deserialize)]
    struct Head {
        id: Option<i64>,
    }
    let head: Head = serde_json::from_slice(message).ok()?;
    let Some(id) = head.id else {
        return Some(message.to_vec());
    };
    let own = id.checked_sub(FRONTEND_IDS).filter(|id| *id >= 0)?;
    let mut value: serde_json::Value = serde_json::from_slice(message).ok()?;
    value["id"] = own.into();
    serde_json::to_vec(&value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A masked client frame, as a browser sends one.
    fn client(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mask = [1, 2, 3, 4];
        let mut out = vec![if fin { 0x80 } else { 0 } | opcode];
        let len = payload.len();
        if len < 126 {
            out.push(0x80 | u8::try_from(len).expect("short"));
        } else {
            out.push(0x80 | 126);
            out.extend_from_slice(&u16::try_from(len).expect("medium").to_be_bytes());
        }
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        out
    }

    #[test]
    fn reads_an_upgrade() {
        let head = "GET /abc123 HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nUpgrade: websocket\r\n\
                    Connection: Upgrade\r\nOrigin: devtools://devtools\r\n\
                    Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13";
        let up = parse_upgrade(head).expect("an upgrade");
        assert_eq!(up.path, "/abc123");
        assert_eq!(up.origin.as_deref(), Some(FRONTEND_ORIGIN));
        assert_eq!(up.key, "dGhlIHNhbXBsZSBub25jZQ==");
    }

    #[test]
    fn refuses_what_is_not_an_upgrade() {
        assert_eq!(parse_upgrade("GET / HTTP/1.1\r\nHost: x"), None);
        assert_eq!(
            parse_upgrade("POST /a HTTP/1.1\r\nUpgrade: websocket\r\nSec-WebSocket-Key: k"),
            None
        );
        assert_eq!(parse_upgrade("GET /a HTTP/1.1\r\nUpgrade: websocket"), None);
        assert_eq!(parse_upgrade(""), None);
    }

    #[test]
    fn accept_key_matches_the_rfc() {
        // The worked example from RFC 6455, section 1.3.
        let answer = accept_response("dGhlIHNhbXBsZSBub25jZQ==");
        assert!(answer.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"));
        assert!(answer.ends_with("\r\n\r\n"));
    }

    #[test]
    fn decodes_frames_as_they_arrive() {
        let bytes = client(true, OP_TEXT, b"hello");
        let mut d = Decoder::default();
        assert_eq!(d.push(&bytes[..3]), Ok(vec![]));
        assert_eq!(
            d.push(&bytes[3..]),
            Ok(vec![Frame::Text(b"hello".to_vec())])
        );
    }

    #[test]
    fn joins_fragments_and_answers_pings_between() {
        let mut bytes = client(false, OP_TEXT, b"hel");
        bytes.extend(client(true, OP_PING, b"p"));
        bytes.extend(client(true, OP_CONTINUATION, b"lo"));
        bytes.extend(client(true, OP_CLOSE, b""));
        let mut d = Decoder::default();
        assert_eq!(
            d.push(&bytes),
            Ok(vec![
                Frame::Ping(b"p".to_vec()),
                Frame::Text(b"hello".to_vec()),
                Frame::Close
            ])
        );
    }

    #[test]
    fn decodes_a_medium_frame() {
        let payload = vec![b'x'; 300];
        let mut d = Decoder::default();
        assert_eq!(
            d.push(&client(true, OP_TEXT, &payload)),
            Ok(vec![Frame::Text(payload)])
        );
    }

    #[test]
    fn refuses_unmasked_and_stray_frames() {
        let mut d = Decoder::default();
        assert_eq!(d.push(&text_frame(b"x")), Err(WireError::Unmasked));
        let mut d = Decoder::default();
        assert_eq!(
            d.push(&client(true, OP_CONTINUATION, b"x")),
            Err(WireError::Bad)
        );
    }

    #[test]
    fn encodes_server_frames() {
        assert_eq!(text_frame(b"hi"), [0x81, 2, b'h', b'i']);
        let medium = text_frame(&[0; 300]);
        assert_eq!(&medium[..4], [0x81, 126, 1, 44]);
        assert_eq!(medium.len(), 304);
        let large = text_frame(&vec![0; 70_000]);
        assert_eq!(&large[..2], [0x81, 127]);
        assert_eq!(large.len(), 70_010);
        assert_eq!(pong_frame(b"p"), [0x8a, 1, b'p']);
        assert_eq!(close_frame(), [0x88, 0]);
    }

    #[test]
    fn frontend_calls_move_into_their_range() {
        let call = to_page(br#"{"id":7,"method":"DOM.enable","params":{}}"#).expect("a call");
        assert_eq!(call.id, 7);
        assert_eq!(call.method, "DOM.enable");
        assert_eq!(call.session, None);
        let framed = to_page(br#"{"id":8,"method":"DOM.enable","sessionId":"S"}"#).expect("a call");
        assert_eq!(framed.session.as_deref(), Some("S"));
        let value: serde_json::Value = serde_json::from_slice(&call.bytes).expect("json");
        assert_eq!(value["id"], FRONTEND_IDS + 7);
        assert_eq!(value["method"], "DOM.enable");
        assert_eq!(to_page(br#"{"method":"x"}"#), None);
        assert_eq!(to_page(b"not json"), None);
    }

    #[test]
    fn only_the_frontends_replies_go_back() {
        let reply = format!(r#"{{"id":{},"result":{{}}}}"#, FRONTEND_IDS + 7);
        assert_eq!(
            to_frontend(reply.as_bytes()).as_deref(),
            Some(br#"{"id":7,"result":{}}"#.as_slice())
        );
        // A reply to tandem's own call stays with tandem.
        assert_eq!(to_frontend(br#"{"id":12,"result":{}}"#), None);
        let event = br#"{"method":"DOM.documentUpdated","params":{}}"#;
        assert_eq!(to_frontend(event).as_deref(), Some(event.as_slice()));
    }

    #[test]
    fn replies_with_the_id_later_still_route() {
        let reply = format!(
            r#"{{"result":{{}},"sessionId":"S","id":{}}}"#,
            FRONTEND_IDS + 3
        );
        let out = to_frontend(reply.as_bytes()).expect("routed");
        let value: serde_json::Value = serde_json::from_slice(&out).expect("json");
        assert_eq!(value["id"], 3);
        assert_eq!(value["sessionId"], "S");
        assert_eq!(to_frontend(br#"{"result":{},"id":4}"#), None);
    }

    #[test]
    fn reads_reply_ids() {
        assert_eq!(reply_id(br#"{"id":42,"result":{}}"#), Some(42));
        assert_eq!(reply_id(br#"{"result":{},"id":9}"#), Some(9));
        assert_eq!(reply_id(br#"{"method":"x","params":{}}"#), None);
    }
}
