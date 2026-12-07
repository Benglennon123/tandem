//! Which pages must never have their frame captured, read without CEF. See
//! `docs/adr/0061-last-frame-on-for-everyone.md`.
//!
//! A page whose main document says `Cache-Control: no-store` asked not to be
//! kept, as Safari keeps such pages out of its back and forward cache. A page
//! with a password or one-time code typed, or its field focused, may show the
//! secret or the moment it was typed. Neither is captured. A check that cannot
//! answer counts as a refusal.
//!
//! The page is checked from inside its main frame, over a process message, so a
//! capture opens no DevTools session in the page's renderer (see
//! [`crate::frame_check`]).

/// True when a `Cache-Control` header value has the `no-store` directive.
pub(crate) fn forbids_storing(cache_control: &str) -> bool {
    cache_control.split(',').any(|directive| {
        directive
            .split('=')
            .next()
            .is_some_and(|name| name.trim().eq_ignore_ascii_case("no-store"))
    })
}

/// Script run in the page's main frame before a capture. Answers its scroll
/// offset and whether a secret field is in use, the focused element is a
/// password or one-time code field or one has a value, as `x,y,secret`.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const CHECK_SCRIPT: &str = r#"(() => {
  const secret = (e) => e instanceof HTMLInputElement &&
    (e.type === 'password' || /\bone-time-code\b/i.test(e.autocomplete || ''));
  let shows = secret(document.activeElement);
  if (!shows) {
    for (const e of document.querySelectorAll('input')) {
      if (secret(e) && e.value) { shows = true; break; }
    }
  }
  return scrollX + ',' + scrollY + ',' + (shows ? 1 : 0);
})()"#;

/// What the page said before a capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Check {
    /// The page is scrolled to its top left.
    pub(crate) at_top: bool,
    /// A password or one-time code field is in use.
    pub(crate) secret: bool,
}

/// Reads the page's answer to [`CHECK_SCRIPT`]. `None` when it is not one,
/// which refuses the capture.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) fn parse_check(text: &str) -> Option<Check> {
    let mut parts = text.split(',');
    let x: f64 = parts.next()?.trim().parse().ok()?;
    let y: f64 = parts.next()?.trim().parse().ok()?;
    let secret = match parts.next()?.trim() {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    if parts.next().is_some() || !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(Check {
        at_top: x.abs() < 1.0 && y.abs() < 1.0,
        secret,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_store_is_read_from_any_directive() {
        assert!(forbids_storing("no-store"));
        assert!(forbids_storing("private, No-Store, max-age=0"));
        assert!(!forbids_storing("no-cache, max-age=0"));
        assert!(!forbids_storing(""));
        assert!(!forbids_storing("x-no-store-hint=1"));
    }

    #[test]
    fn reads_the_pages_answer() {
        assert_eq!(
            parse_check("0,0,0"),
            Some(Check {
                at_top: true,
                secret: false
            })
        );
        assert_eq!(
            parse_check("0,0.5,1"),
            Some(Check {
                at_top: true,
                secret: true
            })
        );
        assert_eq!(
            parse_check("0,300,0"),
            Some(Check {
                at_top: false,
                secret: false
            })
        );
    }

    #[test]
    fn anything_else_refuses() {
        assert_eq!(parse_check(""), None);
        assert_eq!(parse_check("0,0"), None);
        assert_eq!(parse_check("0,0,true"), None);
        assert_eq!(parse_check("0,0,0,0"), None);
        assert_eq!(parse_check("NaN,0,0"), None);
    }

    #[test]
    fn the_script_looks_for_secrets() {
        assert!(CHECK_SCRIPT.contains("password"));
        assert!(CHECK_SCRIPT.contains("one-time-code"));
    }
}
