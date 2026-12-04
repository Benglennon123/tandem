//! Names for files kept one per UTC day, such as `2026-12-04.jsonl`.
//!
//! Memory and responsiveness history both keep a file per day in the profile, named
//! by its date, so the names sort in time order.

/// Seconds in a day.
pub const DAY_SECS: u64 = 86_400;

/// The file name for `day`, counted in days since the Unix epoch: `YYYY-MM-DD.jsonl`.
#[must_use]
pub fn file_name(day: u64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}.jsonl")
}

/// Whether `name` looks like a [`file_name`].
#[must_use]
pub fn is_file_name(name: &str) -> bool {
    name.len() == "2026-01-01.jsonl".len() && name.ends_with(".jsonl")
}

/// Year, month and day of `day` days since the epoch. Howard Hinnant's algorithm.
fn civil(day: u64) -> (u64, u64, u64) {
    let z = day + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_match_the_calendar() {
        assert_eq!(file_name(0), "1970-01-01.jsonl");
        assert_eq!(file_name(20_426), "2025-12-04.jsonl");
        assert_eq!(file_name(20_513), "2026-03-01.jsonl");
        assert!(is_file_name(&file_name(20_513)));
        assert!(!is_file_name("notes.jsonl"));
    }
}
