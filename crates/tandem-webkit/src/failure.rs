//! A failed load as the Chromium net error code that means the same, so the app's
//! problem page explains it in the same words.

/// Chromium's code for a page that failed for a reason not named here.
const FAILED: i32 = -2;

/// The code for an `NSURLErrorDomain` error, or `None` when the load was only
/// cancelled, as a new navigation does.
#[must_use]
pub fn chromium_code(ns_url_error: isize) -> Option<i32> {
    Some(match ns_url_error {
        -999 => return None,
        -1001 => -118,
        -1003 | -1006 => -105,
        -1004 => -102,
        -1005 => -100,
        -1009 => -106,
        -1200 => -107,
        // A certificate that is expired, untrusted, from an unknown root, or not yet valid.
        -1201 | -1204 => -201,
        -1202 | -1203 => -202,
        _ => FAILED,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_match_chromiums() {
        assert_eq!(chromium_code(-1009), Some(-106));
        assert_eq!(chromium_code(-1003), Some(-105));
        assert_eq!(chromium_code(-1202), Some(-202));
        assert_eq!(chromium_code(-1), Some(FAILED));
        assert_eq!(chromium_code(-999), None);
    }
}
