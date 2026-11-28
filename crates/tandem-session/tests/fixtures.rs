//! A cookie jar written by a past build still loads with every persistent cookie.
//!
//! The jar format has been version 1 since persistence landed. The fixture in
//! `fixtures/` has that shape and is never edited. It holds one cookie of each
//! kind: full, with every optional field, with the optional fields left out as an
//! older writer would, already expired, and session only. A format bump adds a
//! fixture here.

#![allow(clippy::expect_used)] // Helpers below are test-only but not `#[test]` fns.

use std::fs;
use std::path::PathBuf;

use tandem_core::SessionId;
use tandem_session::{SameSite, SessionStore};

const JAR: &str = "0b7c9a52-3e41-4f6d-8a2b-9c1d0e2f3a4b";

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{JAR}.json"))
}

fn session() -> SessionId {
    SessionId::from(uuid::Uuid::parse_str(JAR).expect("fixture name is a session id"))
}

/// A profile holding the fixture as its only jar.
fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let cookies = dir.path().join("cookies");
    fs::create_dir_all(&cookies).expect("cookie dir");
    fs::copy(fixture(), cookies.join(format!("{JAR}.json"))).expect("copy fixture");
    dir
}

fn names(store: &SessionStore) -> Vec<String> {
    store
        .cookies(session())
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn version_one_jar_keeps_its_persistent_cookies() {
    let dir = profile();
    let store = SessionStore::open(dir.path()).expect("open");
    let cookies = store.cookies(session());
    let got: Vec<_> = cookies.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        got,
        ["sid", "prefs", "minimal"],
        "expired and session cookies drop"
    );

    let sid = &cookies[0];
    assert_eq!(sid.value, "abc123");
    assert_eq!(sid.domain, "mail.test");
    assert!(sid.host_only && sid.secure && sid.http_only);
    assert_eq!(sid.same_site, Some(SameSite::Lax));
    assert_eq!(sid.expires_at, Some(4_102_444_800_000));
    assert_eq!(sid.created_at, 1_795_564_800_000);

    let prefs = &cookies[1];
    assert_eq!(prefs.value, "theme=dark; a=\"b\"");
    assert_eq!(prefs.path, "/settings");
    assert_eq!(prefs.same_site, Some(SameSite::Strict));

    let minimal = &cookies[2];
    assert!(!minimal.host_only);
    assert_eq!(minimal.same_site, None);
    assert_eq!(minimal.created_at, 0);
}

#[test]
fn version_one_jar_survives_a_save_and_reload() {
    let dir = profile();
    let first = {
        let store = SessionStore::open(dir.path()).expect("open");
        // Any change makes the writer save the jar in today's format.
        store.set(
            session(),
            tandem_session::Cookie::new("fresh", "1", "new.test"),
        );
        store.flush();
        store.cookies(session())
    };
    let store = SessionStore::open(dir.path()).expect("reopen");
    let again = store.cookies(session());
    let persistent: Vec<_> = first.into_iter().filter(|c| c.name != "fresh").collect();
    assert_eq!(again, persistent, "the reloaded jar matches what was saved");
    assert_eq!(names(&store), ["sid", "prefs", "minimal"]);
}
