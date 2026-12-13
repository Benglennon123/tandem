//! A real process killed while it saves never loses the file.
//!
//! The unit tests in `lib.rs` stop a write at each of its steps inside one
//! process. These tests run the writer as a separate process, the way the app
//! runs, and stop it with `SIGKILL`, which no code can catch or clean up after.
//! That is what a crash, a forced quit or an update that kills the old app does.
//!
//! The writer is this test binary run again with [`CHILD`] set. It saves numbered
//! values in a loop and prints each number to stderr once its write returns. The
//! test kills it at a random moment and reads the file: it must hold the last
//! value the writer finished, or the one after if the kill came after its rename.
//! Never nothing, never an older value, never a torn one.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Helpers below are test-only.

use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Set in the writer process to the file it saves.
const CHILD: &str = "DURABLE_KILL_TEST_FILE";

/// Set in the writer process to the name its values carry.
const TAG: &str = "DURABLE_KILL_TEST_TAG";

/// A value of a few kilobytes up to about 36 KB, its length set by `n`, so a
/// write takes long enough to be caught midway and a mix of two values shows.
fn value(tag: &str, n: u64) -> String {
    format!(
        "{tag} {n} {}.",
        "x".repeat(usize::try_from(n % 37).unwrap() * 997)
    )
}

/// The tag and number of a whole value, or why it is not one.
fn parse(bytes: &[u8]) -> Result<(String, u64), String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let mut parts = text.splitn(3, ' ');
    let tag = parts.next().ok_or("no tag")?.to_owned();
    let n: u64 = parts
        .next()
        .ok_or("no number")?
        .parse()
        .map_err(|_| "bad number")?;
    if value(&tag, n) == text {
        Ok((tag, n))
    } else {
        Err(format!("torn value {n} from {tag}"))
    }
}

/// The writer. Does nothing unless this binary was started by [`spawn`].
#[test]
#[ignore = "run only as the writer process"]
fn writer() {
    let (Some(path), Some(tag)) = (std::env::var_os(CHILD), std::env::var(TAG).ok()) else {
        return;
    };
    let path = PathBuf::from(path);
    for n in 0..=u64::MAX {
        // The app logs a failed save and saves again on the next change.
        match tandem_durable::write(&path, value(&tag, n).as_bytes()) {
            Ok(()) => eprintln!("wrote {n}"),
            Err(error) => eprintln!("failed {n}: {error}"),
        }
    }
}

/// A running writer and the numbers it reports as finished.
struct Writer {
    child: Child,
    done: Receiver<u64>,
    reader: std::thread::JoinHandle<()>,
    last: Option<u64>,
}

impl Writer {
    /// Waits for the writer to finish at least `n` writes.
    fn wait_for(&mut self, n: u64) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.last.is_none_or(|last| last + 1 < n) {
            let left = deadline.saturating_duration_since(Instant::now());
            self.last = Some(self.done.recv_timeout(left).expect("writer reports writes"));
        }
    }

    /// Kills the writer with `SIGKILL` and returns the last write it finished.
    fn kill(mut self) -> Option<u64> {
        self.child.kill().expect("kill");
        self.child.wait().expect("reap");
        // The pipe is closed now, so the reader ends once it has passed on every line.
        self.reader.join().expect("reader");
        self.done.try_iter().last().or(self.last)
    }
}

fn spawn(path: &Path, tag: &str) -> Writer {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args(["writer", "--exact", "--ignored", "--nocapture"])
        .env(CHILD, path)
        .env(TAG, tag)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn writer");
    let stderr = child.stderr.take().expect("stderr");
    let (tx, done) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { return };
            if let Some(n) = line.strip_prefix("wrote ").and_then(|n| n.parse().ok())
                && tx.send(n).is_err()
            {
                return;
            }
        }
    });
    Writer {
        child,
        done,
        reader,
        last: None,
    }
}

/// A tiny seeded generator, so the test needs no crate.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Checks that `path` reads cleanly as a whole value from `tag`, and that
/// nothing was moved aside. Returns its number.
fn read_whole(path: &Path, tag: &str, ctx: &str) -> u64 {
    let read = tandem_durable::read(path, parse);
    assert!(
        read.set_aside.is_empty(),
        "{ctx}: set aside {:?}",
        read.set_aside
    );
    assert_eq!(read.outcome(), tandem_durable::Outcome::Clean, "{ctx}");
    let (got_tag, n) = read.value.unwrap_or_else(|| panic!("{ctx}: file lost"));
    assert_eq!(got_tag, tag, "{ctx}");
    n
}

/// Checks that `path` reads cleanly as a whole value from either writer.
fn whole_from_either(path: &Path, ctx: &str) {
    let read = tandem_durable::read(path, parse);
    assert!(
        read.set_aside.is_empty(),
        "{ctx}: set aside {:?}",
        read.set_aside
    );
    assert_eq!(read.outcome(), tandem_durable::Outcome::Clean, "{ctx}");
    assert!(read.value.is_some(), "{ctx}: file lost");
}

#[test]
fn a_killed_writer_leaves_its_last_finished_write() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for round in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let mut writer = spawn(&path, "a");
        writer.wait_for(1 + rng.below(4));
        std::thread::sleep(Duration::from_micros(rng.below(30_000)));
        let last = writer.kill().expect("at least one write");

        let ctx = format!("round {round}, killed after write {last}");
        let got = read_whole(&path, "a", &ctx);
        assert!(got == last || got == last + 1, "{ctx}: read {got}");

        // The next launch saves over whatever the kill left.
        tandem_durable::write(&path, value("a", 1000).as_bytes()).unwrap();
        assert_eq!(read_whole(&path, "a", &ctx), 1000);
    }
}

/// An update relaunches tandem, and the new app reads the session while the old
/// one may still be saving it. Every read must find a whole file and must not
/// move anything aside.
#[test]
fn reading_while_another_process_saves_finds_a_whole_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.json");
    let mut writer = spawn(&path, "a");
    writer.wait_for(1);
    let mut seen = 0;
    for read in 0..300 {
        let n = read_whole(&path, "a", &format!("read {read}"));
        assert!(n >= seen, "read {read}: went back from {seen} to {n}");
        seen = n;
    }
    writer.kill();
}

/// Two tandems saving the same profile at once, as can happen for a moment while
/// an update quits the old app and starts the new one. The file must stay whole
/// and readable, holding a value one of them wrote.
#[test]
fn two_processes_saving_at_once_never_lose_the_file() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let mut a = spawn(&path, "a");
        let mut b = spawn(&path, "b");
        a.wait_for(1);
        b.wait_for(1);
        let until = Instant::now() + Duration::from_millis(100 + rng.below(200));
        let mut read = 0;
        while Instant::now() < until {
            whole_from_either(&path, &format!("round {round}, read {read}"));
            read += 1;
        }
        a.kill();
        b.kill();
        whole_from_either(&path, &format!("round {round}, after the kill"));
    }
}
