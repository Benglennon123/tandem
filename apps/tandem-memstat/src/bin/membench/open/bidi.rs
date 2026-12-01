//! Opens tabs in Firefox and Zen through WebDriver BiDi, which they serve on
//! `--remote-debugging-port`. Only the commands the benchmark needs.

use anyhow::{Context as _, bail};
use serde_json::{Value, json};

use super::ws::Socket;

/// A BiDi session on a running browser.
pub(super) struct Session {
    socket: Socket,
    next: u64,
}

impl Session {
    /// Connects and starts a session.
    pub(super) fn connect(port: u16) -> anyhow::Result<Session> {
        let mut session = Session {
            socket: Socket::connect(port, "/session")?,
            next: 1,
        };
        session.call(
            "session.new",
            json!({ "capabilities": { "alwaysMatch": {} } }),
        )?;
        Ok(session)
    }

    /// Opens `url` in a new tab in front, without waiting for it to load.
    pub(super) fn open(&mut self, url: &str) -> anyhow::Result<()> {
        let tab = self.call(
            "browsingContext.create",
            json!({ "type": "tab", "background": false }),
        )?;
        let context = tab["context"]
            .as_str()
            .context("no context for the new tab")?;
        self.call(
            "browsingContext.navigate",
            json!({ "context": context, "url": url, "wait": "none" }),
        )?;
        Ok(())
    }

    /// Sends one command and returns its result, skipping events.
    fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next;
        self.next += 1;
        self.socket
            .send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
        loop {
            let reply: Value = serde_json::from_str(&self.socket.receive()?)
                .with_context(|| format!("reading the reply to {method}"))?;
            if reply["id"].as_u64() != Some(id) {
                continue;
            }
            return result(reply).with_context(|| method.to_owned());
        }
    }
}

/// The result of a reply, or its error.
fn result(mut reply: Value) -> anyhow::Result<Value> {
    if reply["type"] == "error" {
        bail!("{}: {}", reply["error"], reply["message"]);
    }
    Ok(reply["result"].take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_give_their_result_or_error() -> anyhow::Result<()> {
        let ok = json!({ "id": 1, "type": "success", "result": { "context": "c" } });
        assert_eq!(result(ok)?["context"], "c");
        let error =
            json!({ "id": 2, "type": "error", "error": "no such frame", "message": "gone" });
        assert!(result(error).is_err());
        Ok(())
    }
}
