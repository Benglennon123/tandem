//! Opens tabs in Firefox and Zen through WebDriver BiDi, which they serve on
//! `--remote-debugging-port`. Only the commands the benchmark needs.

use anyhow::{Context as _, bail};
use serde_json::{Value, json};

use tandem_memstat::ws::Socket;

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
            json!({ "type": "tab", "background": true }),
        )?;
        let context = tab["context"]
            .as_str()
            .context("no context for the new tab")?;
        for step in to_front(context, url) {
            if step.wait {
                self.call(step.method, step.params)?;
            } else {
                self.send(step.method, step.params)?;
            }
        }
        Ok(())
    }

    /// Sends one command and returns its result, skipping events and the
    /// replies to commands sent without waiting.
    fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.send(method, params)?;
        loop {
            let reply: Value = serde_json::from_str(&self.socket.receive()?)
                .with_context(|| format!("reading the reply to {method}"))?;
            if reply["id"].as_u64() != Some(id) {
                continue;
            }
            return result(reply).with_context(|| method.to_owned());
        }
    }

    /// Sends one command without waiting for its reply, and returns its id.
    fn send(&mut self, method: &str, params: Value) -> anyhow::Result<u64> {
        let id = self.next;
        self.next += 1;
        self.socket
            .send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
        Ok(id)
    }
}

/// One BiDi command, and whether to wait for its reply.
struct Step {
    method: &'static str,
    params: Value,
    wait: bool,
}

/// Brings a new background tab to the front, then loads `url` in it.
///
/// Firefox and Zen answer `browsingContext.activate`, and `create` in front,
/// only once their window takes focus. A window opened in the background never
/// does, so the answer never comes, though the tab is in front at once. So the
/// tab is created in the background, which answers, and activated without
/// waiting. Activating never takes focus from the human's app.
fn to_front(context: &str, url: &str) -> [Step; 2] {
    [
        Step {
            method: "browsingContext.activate",
            params: json!({ "context": context }),
            wait: false,
        },
        Step {
            method: "browsingContext.navigate",
            params: json!({ "context": context, "url": url, "wait": "none" }),
            wait: true,
        },
    ]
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

    #[test]
    fn a_new_tab_comes_to_the_front_without_waiting_for_focus() {
        let [activate, navigate] = to_front("c", "http://a.localhost/");
        assert_eq!(activate.method, "browsingContext.activate");
        assert!(!activate.wait);
        assert_eq!(activate.params["context"], "c");
        assert!(navigate.wait);
        assert_eq!(navigate.params["wait"], "none");
    }
}
