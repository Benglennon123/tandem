//! Saved passwords from Firefox and Zen, decrypted with NSS's scheme.
//!
//! Each profile keeps its logins in `logins.json` and the keys that encrypt them in
//! `key4.db`, wrapped with the profile's primary password. Most profiles have none,
//! so the keys open with an empty password and no macOS prompt shows. A profile whose
//! human set a primary password is left alone and reported: tandem does not ask for
//! it yet. Nothing here is written anywhere.

mod der;
mod key4;
mod pbe;
mod sdr;

use std::path::Path;

use serde::Deserialize;

use super::{Candidate, PasswordImport, SavedPassword, newest};
use crate::logins::profiles;
use crate::{ImportError, Source};
use key4::Unlocked;

/// `logins.json`, as far as the import reads it. Each login is read on its own, so
/// one damaged entry does not cost the rest.
#[derive(Deserialize)]
struct Store {
    #[serde(default)]
    logins: Vec<serde_json::Value>,
}

/// One login. The encrypted values are base64 and never logged.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    /// The site's origin, such as `https://example.com`.
    hostname: String,
    /// Set for an HTTP sign-in, which is not a form's login.
    #[serde(default)]
    http_realm: Option<String>,
    encrypted_username: String,
    encrypted_password: String,
    #[serde(default)]
    time_last_used: i64,
}

/// Reads every Firefox or Zen profile `source` holds into `found`.
pub(super) fn read(
    source: Source,
    home: &Path,
    found: &mut PasswordImport,
) -> Result<(), ImportError> {
    let mut candidates = Vec::new();
    let mut locked = 0;
    for profile in profiles(source, &source.data_dir(home))? {
        let entries = entries(source, &profile, found)?;
        if entries.is_empty() {
            continue;
        }
        let keys = match key4::unlock(source, &profile, b"")? {
            Unlocked::Keys(keys) => keys,
            Unlocked::PrimaryPassword => {
                locked += entries.len();
                continue;
            }
        };
        for entry in entries {
            let username = sdr::decrypt(&keys, &entry.encrypted_username);
            let password = sdr::decrypt(&keys, &entry.encrypted_password);
            let (Some(username), Some(password)) = (username, password) else {
                found.unreadable += 1;
                continue;
            };
            if password.is_empty() {
                continue;
            }
            let url = format!("{}/", entry.hostname.trim_end_matches('/'));
            candidates.push(Candidate {
                site: url.clone(),
                used: entry.time_last_used,
                login: SavedPassword {
                    url,
                    username: username.to_string(),
                    password,
                },
            });
        }
    }
    // The login used last wins when two profiles hold the same one.
    found.passwords.extend(newest(candidates));
    if locked > 0 && found.passwords.is_empty() {
        return Err(ImportError::PrimaryPassword(source));
    }
    found.unreadable += locked;
    Ok(())
}

/// The form logins in one profile's `logins.json`. An entry that is not a login is
/// counted in `found` as unreadable.
fn entries(
    source: Source,
    profile: &Path,
    found: &mut PasswordImport,
) -> Result<Vec<Entry>, ImportError> {
    let path = profile.join("logins.json");
    let bytes = std::fs::read(&path).map_err(|e| source.io_error(&path, e))?;
    let store: Store = serde_json::from_slice(&bytes).map_err(|e| ImportError::Logins {
        path: path.clone(),
        reason: e.to_string(),
    })?;
    let mut entries = Vec::new();
    for value in store.logins {
        let Ok(entry) = serde_json::from_value::<Entry>(value) else {
            found.unreadable += 1;
            continue;
        };
        if entry.http_realm.is_none()
            && (entry.hostname.starts_with("https://") || entry.hostname.starts_with("http://"))
        {
            entries.push(entry);
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rusqlite::Connection;

    use super::*;

    /// A profile's `key4.db` values and logins.
    struct Fixture {
        /// `metaData.item1`: the global salt.
        salt: &'static str,
        /// `metaData.item2`: the encrypted check value.
        check: &'static str,
        /// `nssPrivate.a11`: the wrapped key.
        key: &'static str,
        /// Site, `encryptedUsername`, `encryptedPassword`.
        logins: &'static [(&'static str, &'static str, &'static str)],
    }

    /// `nssPrivate.a102`: the ID NSS gives the key that encrypts logins.
    const KEY_ID: &str = "f8000000000000000000000000000001";

    /// What every fixture's logins decrypt to: site, username, password.
    const PLAIN: [(&str, &str, &str); 3] = [
        ("https://example.com/", "ada", "hunter2"),
        (
            "https://news.example.org/",
            "",
            "correct horse battery staple",
        ),
        ("https://münchen.example/", "zoë", "pässwörd-✓"),
    ];

    // The three fixtures below were made by NSS itself, not by this code: Firefox
    // 161's own libnss3, driven on an empty folder with NSS_InitReadWrite,
    // PK11_InitPin and PK11SDR_EncryptWithMechanism. The values are that folder's
    // key4.db rows and the encrypted strings, copied as they were.

    /// No primary password, logins in 3DES-CBC, as Firefox wrote them until 144.
    const NSS_3DES: Fixture = Fixture {
        salt: "fafb190ace0955b98b24e9e98cf03366bab490a0",
        check: "308181306d06092a864886f70d01050d3060304106092a864886f70d01050c303404202f307ffba95346965deee75cb6ae498ad5f89565a29aaa46fa213a80cf964bc1020101020120300a06082a864886f70d0209301b060960864801650304012a040e46037852b7684be41513821c9ac40410263108a3379bbf0f80cf8f42a9ddf5d7",
        key: "308191306d06092a864886f70d01050d3060304106092a864886f70d01050c303404202e38bafe154c5b3f050c19e6e93774f72361b98c01841746c57b497416ca014a020101020120300a06082a864886f70d0209301b060960864801650304012a040ec4b6356b3fcedaa03c7bd4a618cb04208b4332b41c26f1941639ef7f0f189215100fd3c43d1790d89cd96cd7b989af54",
        logins: &[
            (
                "https://example.com",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECHWzOSJ23isHBAh5u1I+iycfHg==",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECNGPqFHJ3nkBBAjaM3y2B+9A2A==",
            ),
            (
                "https://news.example.org",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECCZ1QZkeW6tzBAgm6jWvrdsQZw==",
                "MEoEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECHG7EWQDpZ6WBCCf09Nbw08i4Yuo2YEoarG5QfEnw37OE0H/D1PFUPf48A==",
            ),
            (
                "https://münchen.example",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECPgNBAwsHxO9BAgHVbUUXcLwlA==",
                "MDoEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECEvAGQ1nk27UBBCa1j/hK2HsSkXC2gKFVH+i",
            ),
        ],
    };

    /// No primary password, logins in AES-256-CBC, as Firefox writes them now.
    const NSS_AES: Fixture = Fixture {
        salt: "c84396bfaf569f1c26a2257b154b9c43c9c8e40f",
        check: "308181306d06092a864886f70d01050d3060304106092a864886f70d01050c30340420a2bfb96638ae275a52aeb01bd7ca61db1e063502bdd7c8bba5023e9dfed0153a020101020120300a06082a864886f70d0209301b060960864801650304012a040e7d3eca763b466e29ec4fea54bbcb04108d6b1cb863210df628c80243fe0f2a94",
        key: "3081a1306d06092a864886f70d01050d3060304106092a864886f70d01050c30340420c45081e59352a475c340d412ad96309a342b1861c9d2509895c1e9367bfeaa5f020101020120300a06082a864886f70d0209301b060960864801650304012a040e12e63a9d500bdc3f6e6914bfc45a043085c33fdbffbdf5d2dd0d6e3fcc22dd441a671918beedc423c44833f399d6d5aadb98ea52eafc5241860e3dd5c5e83c62",
        logins: &[
            (
                "https://example.com",
                "MEMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBDQXkf94QXpEQllLOkPo4b7BBAC08YjLnGST8YVR6kQzhHa",
                "MEMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBBYSuOavhfUD+CW5XfJiXKgBBBGD7/bTm3086UJHx4Homyf",
            ),
            (
                "https://news.example.org",
                "MEMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBCF8P4h+2OTnAaH+t1JYUheBBAJPQDp/jHmuKUBVe9Pf1GJ",
                "MFMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBDLHkGWFU/hlv1mOQq5sWnPBCArfOn2GGhrJGp0QfW7dTUGPCm2m3E7Pf+p65xc3+NJZg==",
            ),
            (
                "https://münchen.example",
                "MEMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBBAO/zWeR/NaVrgiAq3tj60BBDlMwpB8kd/gs9T9cLMjTDP",
                "MEMEEPgAAAAAAAAAAAAAAAAAAAEwHQYJYIZIAWUDBAEqBBBkSkdPw3sSWFLN3feqKNtcBBArjd6Tc+jBB6o3vw/4IZzi",
            ),
        ],
    };

    /// The primary password `sesame`, which makes NSS use 10,000 PBKDF2 rounds, a
    /// 48 byte salt and SHA-384 over it.
    const NSS_PRIMARY: Fixture = Fixture {
        salt: "f3392d4b083d1c006a172927038dd1c020b150c9c482cc64f5310a120155684e3df0da65a5ae13ec059b2b2eaa8589ea",
        check: "308182306e06092a864886f70d01050d3061304206092a864886f70d01050c30350420261b13d796f5d118a0d9f924beeac86c2f1a74a583d61235a27ecdb7a85bbc7a02022710020120300a06082a864886f70d0209301b060960864801650304012a040e12a7c96e34ee599e823d050d05ca0410c1f92f4bdfcf5ba6b4fbb05335f3e78e",
        key: "308192306e06092a864886f70d01050d3061304206092a864886f70d01050c30350420ed6cee2d9edf89a0a89f442d912be69d992fe7e27704b83bde5497aed0b3190702022710020120300a06082a864886f70d0209301b060960864801650304012a040e6f333b8bfc03fd0f8f4e88b94fb804206026e23af76e07b711431ce951279a72b4609a6389990e2c5643b1ecc3c7acfd",
        logins: &[
            (
                "https://example.com",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECHac1LhdaqXKBAgG7hJVDHSeag==",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECE0YsyCR1wHXBAgqnlMAoJ/N0g==",
            ),
            (
                "https://news.example.org",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECDNINBorU2CeBAhdgME2xolZfw==",
                "MEoEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECPk7rU5E7E0BBCBRQyzo6b6ot0f27RGpHWILhw+F84a3f/roDy3j2YuCYw==",
            ),
            (
                "https://münchen.example",
                "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECK/qtegHsMTSBAhMeoTpSO2wzg==",
                "MDoEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECB6Qu+G3HHuOBBCjRV5DoiRvbmrbEfqzv7Nt",
            ),
        ],
    };

    /// A profile from before Firefox 72: NSS's SHA-1 key derivation and 3DES. No NSS
    /// here writes that any more, so this one was made with Python's `hashlib` and
    /// `hmac` and the `openssl` command, following NSS's scheme, not with this code.
    const OLD_SHA1_3DES: Fixture = Fixture {
        salt: "101112131415161718191a1b1c1d1e1f20212223",
        check: "303c3028060b2a864886f70d010c05010330190414606162636465666768696a6b6c6d6e6f707172730201010410f70b539dbb07117505a447d63d24700a",
        key: "304c3028060b2a864886f70d010c05010330190414808182838485868788898a8b8c8d8e8f90919293020101042039a776e221f7f9b563c11c906d3326b678a0d34e5b08c4fb97e18fa65913112b",
        logins: &[(
            "https://old.example",
            "MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECAECAwQFBgcIBAjK3DcZT3i5Fg==",
            "MEIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECAkKCwwNDg8QBBihRl8JhZb1IVCQ30qAoBbYTxHlC+ZMOiU=",
        )],
    };

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap_or_else(|e| panic!("{e}")))
            .collect()
    }

    /// Writes `fixture` as profile `name` of `source` under `home`.
    fn profile(home: &Path, source: Source, name: &str, fixture: &Fixture) {
        let dir = source.data_dir(home).join(name);
        assert!(fs::create_dir_all(&dir).is_ok());
        let conn = Connection::open(dir.join("key4.db")).unwrap_or_else(|e| panic!("{e}"));
        let made = conn.execute_batch(
            "CREATE TABLE metaData (id PRIMARY KEY UNIQUE ON CONFLICT REPLACE, item1, item2);
             CREATE TABLE nssPrivate (id PRIMARY KEY UNIQUE ON CONFLICT ABORT, a11, a102);",
        );
        assert!(made.is_ok(), "{made:?}");
        let meta = conn.execute(
            "INSERT INTO metaData VALUES ('password', ?1, ?2)",
            rusqlite::params![hex(fixture.salt), hex(fixture.check)],
        );
        assert!(meta.is_ok(), "{meta:?}");
        let key = conn.execute(
            "INSERT INTO nssPrivate VALUES (1, ?1, ?2)",
            rusqlite::params![hex(fixture.key), hex(KEY_ID)],
        );
        assert!(key.is_ok(), "{key:?}");
        let logins: Vec<_> = fixture
            .logins
            .iter()
            .enumerate()
            .map(|(i, (site, user, pass))| {
                serde_json::json!({
                    "id": i + 1, "hostname": site, "httpRealm": null, "formSubmitURL": site,
                    "encryptedUsername": user, "encryptedPassword": pass, "encType": 1,
                    "timeLastUsed": 100 - i,
                })
            })
            .collect();
        let json = serde_json::json!({ "nextId": logins.len() + 1, "logins": logins });
        assert!(fs::write(dir.join("logins.json"), json.to_string()).is_ok());
    }

    fn read_all(source: Source, home: &Path) -> Result<PasswordImport, ImportError> {
        let mut found = PasswordImport::default();
        read(source, home, &mut found).map(|()| found)
    }

    fn summary(found: &PasswordImport) -> Vec<(String, String, String)> {
        found
            .passwords
            .iter()
            .map(|p| (p.url.clone(), p.username.clone(), p.password.to_string()))
            .collect()
    }

    fn plain() -> Vec<(String, String, String)> {
        PLAIN
            .iter()
            .map(|(site, user, pass)| ((*site).into(), (*user).into(), (*pass).into()))
            .collect()
    }

    #[test]
    fn decrypts_what_nss_wrote_in_3des_and_in_aes() {
        for (source, fixture) in [(Source::Firefox, &NSS_3DES), (Source::Zen, &NSS_AES)] {
            let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
            profile(home.path(), source, "abc.default-release", fixture);
            let found = read_all(source, home.path()).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(summary(&found), plain());
            assert_eq!(found.unreadable, 0);
        }
    }

    #[test]
    fn decrypts_a_profile_from_before_firefox_72() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Firefox, "old.default", &OLD_SHA1_3DES);
        let found = read_all(Source::Firefox, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [(
                "https://old.example/".into(),
                "grace".into(),
                "old-profile-secret".into()
            )]
        );
    }

    #[test]
    fn a_primary_password_is_its_own_error() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(
            home.path(),
            Source::Zen,
            "abc.Default (release)",
            &NSS_PRIMARY,
        );
        let locked = read_all(Source::Zen, home.path());
        assert!(matches!(
            locked,
            Err(ImportError::PrimaryPassword(Source::Zen))
        ));
    }

    #[test]
    fn the_primary_password_opens_what_nss_locked() {
        // tandem does not ask for it yet. This holds the 10,000 round path to NSS's
        // own output for when it does.
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Zen, "p", &NSS_PRIMARY);
        let dir = Source::Zen.data_dir(home.path()).join("p");
        let unlocked = key4::unlock(Source::Zen, &dir, b"sesame");
        let Ok(Unlocked::Keys(keys)) = unlocked else {
            panic!("the primary password did not open the keys");
        };
        let password = sdr::decrypt(&keys, NSS_PRIMARY.logins[0].2);
        assert_eq!(password.as_deref().map(String::as_str), Some("hunter2"));
        assert!(matches!(
            key4::unlock(Source::Zen, &dir, b"wrong"),
            Ok(Unlocked::PrimaryPassword)
        ));
    }

    #[test]
    fn a_locked_profile_next_to_an_open_one_is_counted() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Zen, "a.open", &NSS_AES);
        profile(home.path(), Source::Zen, "b.locked", &NSS_PRIMARY);
        let found = read_all(Source::Zen, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(summary(&found), plain());
        assert_eq!(found.unreadable, 3);
    }

    #[test]
    fn the_same_login_in_two_profiles_comes_across_once() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Firefox, "a", &NSS_3DES);
        profile(home.path(), Source::Firefox, "b", &NSS_AES);
        let found = read_all(Source::Firefox, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(summary(&found), plain());
    }

    #[test]
    fn skips_http_sign_ins_and_counts_what_does_not_decrypt() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Firefox, "a", &NSS_3DES);
        let path = Source::Firefox.data_dir(home.path()).join("a/logins.json");
        let (user, pass) = (NSS_3DES.logins[0].1, NSS_3DES.logins[0].2);
        // An HTTP sign-in, a login another key encrypted, one cut short, a sync
        // record with no site, and two entries that are no logins at all.
        let json = serde_json::json!({ "logins": [
            { "hostname": "https://router.example", "httpRealm": "admin",
              "encryptedUsername": user, "encryptedPassword": pass },
            { "hostname": "https://other-key.example", "httpRealm": null,
              "encryptedUsername": user, "encryptedPassword": NSS_AES.logins[0].2 },
            { "hostname": "https://cut.example",
              "encryptedUsername": user, "encryptedPassword": &pass[..pass.len() - 8] },
            { "hostname": "chrome://FirefoxAccounts", "httpRealm": null,
              "encryptedUsername": user, "encryptedPassword": pass },
            { "hostname": "https://no-password.example", "encryptedUsername": user },
            "not a login",
            { "hostname": "https://example.com", "httpRealm": null,
              "encryptedUsername": user, "encryptedPassword": pass },
        ]});
        assert!(fs::write(path, json.to_string()).is_ok());
        let found = read_all(Source::Firefox, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            summary(&found),
            [(
                "https://example.com/".into(),
                "ada".into(),
                "hunter2".into()
            )]
        );
        assert_eq!(found.unreadable, 4);
    }

    #[test]
    fn a_profile_without_keys_reads_nothing_and_says_so() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Zen, "a", &NSS_AES);
        let dir = Source::Zen.data_dir(home.path()).join("a");
        assert!(fs::remove_file(dir.join("key4.db")).is_ok());
        let found = read_all(Source::Zen, home.path()).unwrap_or_else(|e| panic!("{e}"));
        assert!(found.passwords.is_empty());
        assert_eq!(found.unreadable, 3);
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        profile(home.path(), Source::Zen, "a", &NSS_AES);
        let dir = Source::Zen.data_dir(home.path()).join("a");
        assert!(fs::write(dir.join("key4.db"), b"not a database").is_ok());
        assert!(matches!(
            read_all(Source::Zen, home.path()),
            Err(ImportError::Logins { .. })
        ));
        assert!(fs::write(dir.join("logins.json"), b"{ not json").is_ok());
        assert!(matches!(
            read_all(Source::Zen, home.path()),
            Err(ImportError::Logins { .. })
        ));
    }
}
