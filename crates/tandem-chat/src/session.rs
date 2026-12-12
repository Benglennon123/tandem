//! One running chat: the agent's process, its input, and a thread that reads what
//! it writes and hands each [`Event`] on.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Mutex;

use super::ChatError;
use super::command::Runner;
use super::stream::{Event, parse_line, user_line};

/// A chat's process, from start until [`Session::stop`] or drop.
pub struct Session {
    child: Mutex<Child>,
    input: Mutex<Option<ChildStdin>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Session {
    /// Starts the agent. `on_event` runs on a reader thread for each event, and once
    /// more with `None` when the process has ended.
    ///
    /// # Errors
    /// [`ChatError::Folder`] or [`ChatError::Start`].
    pub fn start(
        runner: &Runner,
        on_event: impl Fn(Option<Event>) + Send + 'static,
    ) -> Result<Self, ChatError> {
        std::fs::create_dir_all(&runner.folder).map_err(|source| ChatError::Folder {
            path: runner.folder.clone(),
            source,
        })?;
        let mut child = runner
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| ChatError::Start {
                program: runner.program.display().to_string(),
                source,
            })?;
        tracing::info!(pid = child.id(), "chat agent started");
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    for event in parse_line(&line) {
                        on_event(Some(event));
                    }
                }
                on_event(None);
            });
        }
        if let Some(err) = child.stderr.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    tracing::debug!(%line, "chat agent stderr");
                }
            });
        }
        let input = child.stdin.take();
        Ok(Self {
            child: Mutex::new(child),
            input: Mutex::new(input),
        })
    }

    /// Sends the human's message.
    ///
    /// # Errors
    /// [`ChatError::Stopped`] once the agent has ended.
    pub fn send(&self, text: &str) -> Result<(), ChatError> {
        let mut input = self.input.lock().map_err(|_| ChatError::Stopped)?;
        let pipe = input.as_mut().ok_or(ChatError::Stopped)?;
        let line = user_line(text);
        pipe.write_all(line.as_bytes())
            .and_then(|()| pipe.write_all(b"\n"))
            .and_then(|()| pipe.flush())
            .map_err(|_| ChatError::Stopped)
    }

    /// Ends the chat: closes its input, then ends the process.
    pub fn stop(&self) {
        if let Ok(mut input) = self.input.lock() {
            input.take();
        }
        if let Ok(mut child) = self.child.lock() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
            tracing::info!("chat agent stopped");
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A stand-in agent: a shell that answers each line with a reply and a result.
    fn echo_agent(dir: &std::path::Path) -> Runner {
        let script = dir.join("agent.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}'\n\
             while read line; do\n\
             echo '{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"heard you\"}]}}'\n\
             echo '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"total_cost_usd\":0.01}'\n\
             done\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        Runner {
            program: script,
            bridge: "/nowhere/tandem-mcp".into(),
            socket: None,
            folder: dir.join("chat"),
        }
    }

    #[test]
    fn a_message_gets_a_reply_and_stop_ends_it() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let session = Session::start(&echo_agent(dir.path()), move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            next(),
            Some(Event::Started {
                session: "s1".into()
            })
        );
        session.send("hello").unwrap();
        assert_eq!(next(), Some(Event::Text("heard you".into())));
        assert!(matches!(next(), Some(Event::Done { error: None, .. })));
        session.stop();
        assert_eq!(next(), None);
        assert!(matches!(session.send("again"), Err(ChatError::Stopped)));
    }

    #[test]
    fn a_missing_program_fails_to_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut runner = echo_agent(dir.path());
        runner.program = dir.path().join("no-such-claude");
        assert!(matches!(
            Session::start(&runner, |_| {}),
            Err(ChatError::Start { .. })
        ));
    }
}
