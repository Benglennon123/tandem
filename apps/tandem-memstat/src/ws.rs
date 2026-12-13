//! The smallest WebSocket client the benchmarks need, for WebDriver BiDi and the
//! DevTools protocol: text messages to and from a local browser, with no
//! extensions. RFC 6455.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use anyhow::{Context as _, bail};

/// Fails unless an HTTP response head says 200 or 101.
pub fn expect_ok(head: &str, what: &str) -> anyhow::Result<()> {
    let status = head.lines().next().unwrap_or("");
    if !(status.contains(" 200") || status.contains(" 101")) {
        bail!("{what}: {status}");
    }
    Ok(())
}

/// A fixed handshake key. The server only echoes a hash of it back.
const KEY: &str = "dGFuZGVtLW1lbWJlbmNoIQ==";
/// Client frames must be masked. Any key works on a local socket.
const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];
/// The longest a browser may take to answer one command.
const REPLY_WAIT: Duration = Duration::from_secs(30);

/// An open WebSocket.
pub struct Socket {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Socket {
    /// Connects to `ws://127.0.0.1:{port}{path}`.
    pub fn connect(port: u16, path: &str) -> anyhow::Result<Socket> {
        let mut writer = TcpStream::connect(("127.0.0.1", port)).context("connecting")?;
        writer.set_read_timeout(Some(REPLY_WAIT))?;
        write!(
            writer,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let mut reader = BufReader::new(writer.try_clone()?);
        let mut head = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                bail!("the socket closed during the handshake");
            }
            if line == "\r\n" {
                break;
            }
            head.push_str(&line);
        }
        expect_ok(&head, path)?;
        Ok(Socket { reader, writer })
    }

    /// Sends one text message.
    pub fn send(&mut self, text: &str) -> anyhow::Result<()> {
        self.writer.write_all(&frame(0x1, text.as_bytes()))?;
        Ok(())
    }

    /// The next text message, or `None` if none starts within `wait`. Only the
    /// wait for its first byte is bounded, so a message is never cut short.
    pub fn receive_within(&mut self, wait: Duration) -> anyhow::Result<Option<String>> {
        if self.reader.buffer().is_empty() {
            // Both halves share one socket, so the timeout covers the reader.
            self.writer
                .set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
            let filled = self.reader.fill_buf().map(|b| !b.is_empty());
            self.writer.set_read_timeout(Some(REPLY_WAIT))?;
            match filled {
                Ok(true) => {}
                Ok(false) => bail!("the browser closed the socket"),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e.into()),
            }
        }
        self.receive().map(Some)
    }

    /// The next text message, answering pings on the way.
    pub fn receive(&mut self) -> anyhow::Result<String> {
        let mut message = Vec::new();
        loop {
            let mut head = [0u8; 2];
            self.reader.read_exact(&mut head)?;
            let (fin, opcode) = (head[0] & 0x80 != 0, head[0] & 0x0f);
            let len = match head[1] & 0x7f {
                126 => {
                    let mut n = [0u8; 2];
                    self.reader.read_exact(&mut n)?;
                    u64::from(u16::from_be_bytes(n))
                }
                127 => {
                    let mut n = [0u8; 8];
                    self.reader.read_exact(&mut n)?;
                    u64::from_be_bytes(n)
                }
                n => u64::from(n),
            };
            let mut payload = vec![0u8; usize::try_from(len).context("frame too long")?];
            self.reader.read_exact(&mut payload)?;
            match opcode {
                0x8 => bail!("the browser closed the socket"),
                0x9 => self.writer.write_all(&frame(0xa, &payload))?,
                0xa => {}
                _ => {
                    message.extend_from_slice(&payload);
                    if fin {
                        return String::from_utf8(message).context("a message was not text");
                    }
                }
            }
        }
    }
}

/// One masked, final frame.
fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => out.push(0x80 | n as u8),
        n if n <= usize::from(u16::MAX) => {
            out.push(0x80 | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&MASK);
    out.extend(payload.iter().zip(MASK.iter().cycle()).map(|(b, m)| b ^ m));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn frames_are_masked_with_their_length() {
        let f = frame(0x1, b"hi");
        assert_eq!(&f[..2], &[0x81, 0x82]);
        assert_eq!(f[6] ^ MASK[0], b'h');
        assert_eq!(f[7] ^ MASK[1], b'i');
        let long = frame(0x1, &[0u8; 300]);
        assert_eq!(&long[1..4], &[0x80 | 126, 1, 44]);
    }

    #[test]
    fn talks_to_a_server() -> anyhow::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let server = std::thread::spawn(move || -> anyhow::Result<Vec<u8>> {
            let (mut stream, _) = listener.accept()?;
            let mut reader = BufReader::new(stream.try_clone()?);
            let mut line = String::new();
            while reader.read_line(&mut line)? > 2 {
                line.clear();
            }
            stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")?;
            // A ping, then a reply split over two frames.
            stream.write_all(&[0x89, 0x00, 0x01, 0x02, b'{', b'}', 0x80, 0x01, b' '])?;
            let mut got = [0u8; 14];
            reader.read_exact(&mut got)?;
            Ok(got.to_vec())
        });
        let mut socket = Socket::connect(port, "/session")?;
        socket.send("ok")?;
        assert_eq!(socket.receive()?, "{} ");
        let got = server
            .join()
            .map_err(|_| anyhow::anyhow!("server panicked"))??;
        // "ok" first, then the pong.
        assert_eq!(&got[..2], &[0x81, 0x82]);
        assert_eq!(&got[8..10], &[0x8a, 0x80]);
        Ok(())
    }
}
