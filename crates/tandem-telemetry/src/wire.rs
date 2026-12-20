//! The shape events take on the way out: PostHog's batch format.
//!
//! Every event carries the same few context properties: tandem's version, the
//! macOS version and the chip, a random install ID, whose install it is and a
//! random ID for this launch. Person profiles and GeoIP lookups are switched off
//! per event, so PostHog keeps no profile of anyone and does not place them on a
//! map.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One event, ready to send. Also the line written to the local log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The event name.
    pub event: String,
    /// The install ID.
    pub distinct_id: String,
    /// When it happened, RFC 3339 in UTC.
    pub timestamp: String,
    /// The event's properties and the shared context.
    pub properties: Map<String, Value>,
}

/// What every event from this launch shares.
#[derive(Debug, Clone)]
pub(crate) struct Context {
    /// The install ID.
    pub(crate) install: String,
    /// A fresh ID per launch.
    pub(crate) session: String,
    /// tandem's version.
    pub(crate) version: String,
    /// The macOS version, such as `15.2`.
    pub(crate) os_version: String,
    /// Whole weeks since this install began, for retention by install week.
    pub(crate) install_week: u64,
    /// Whose install this is: `person`, `maker` or `automation`.
    pub(crate) install_kind: &'static str,
}

impl Context {
    /// A record of `event` with `properties`, stamped now.
    pub(crate) fn record(&self, event: &str, mut properties: Map<String, Value>) -> Record {
        let shared = [
            ("$lib", Value::from("tandem")),
            ("$lib_version", Value::from(self.version.clone())),
            ("$os", Value::from("macOS")),
            ("$os_version", Value::from(self.os_version.clone())),
            ("$session_id", Value::from(self.session.clone())),
            ("arch", Value::from(std::env::consts::ARCH)),
            ("channel", Value::from(crate::consent::channel())),
            ("install_week", Value::from(self.install_week)),
            ("install_kind", Value::from(self.install_kind)),
            ("$process_person_profile", Value::from(false)),
            ("$geoip_disable", Value::from(true)),
        ];
        for (k, v) in shared {
            properties.insert(k.to_owned(), v);
        }
        Record {
            event: event.to_owned(),
            distinct_id: self.install.clone(),
            timestamp: rfc3339(SystemTime::now()),
            properties,
        }
    }
}

/// The JSON body for PostHog's `/batch/` endpoint.
pub(crate) fn batch_body(key: &str, records: &[Record]) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::json!({ "api_key": key, "batch": records }))
}

/// `t` as RFC 3339 in UTC, to the second, such as `2026-11-28T09:30:00Z`.
pub(crate) fn rfc3339(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Year, month and day of a day count since 1970-01-01. Howard Hinnant's
/// `civil_from_days`.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn cx() -> Context {
        Context {
            install: "i".into(),
            session: "s".into(),
            version: "0.0.0".into(),
            os_version: "15.2".into(),
            install_week: 3,
            install_kind: "person",
        }
    }

    #[test]
    fn timestamps_are_rfc3339() {
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_795_858_200);
        assert_eq!(rfc3339(t), "2026-11-28T09:30:00Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(rfc3339(leap), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn records_keep_no_profile_and_no_location() {
        let r = cx().record("app_started", Map::new());
        assert_eq!(r.distinct_id, "i");
        assert_eq!(r.properties["$process_person_profile"], false);
        assert_eq!(r.properties["$geoip_disable"], true);
        assert_eq!(r.properties["$session_id"], "s");
        assert_eq!(r.properties["install_week"], 3);
        assert_eq!(r.properties["install_kind"], "person");
        // Tests are debug builds, which never send, so they read as dev.
        assert_eq!(r.properties["channel"], "dev");
    }

    #[test]
    fn the_batch_names_the_key() -> serde_json::Result<()> {
        let body = batch_body("phc_x", &[cx().record("e", Map::new())])?;
        let v: Value = serde_json::from_slice(&body)?;
        assert_eq!(v["api_key"], "phc_x");
        assert_eq!(v["batch"][0]["event"], "e");
        Ok(())
    }
}
