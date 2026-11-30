//! The WHATWG URL work behind the sandbox's `URL` and `URLSearchParams`.
//!
//! `url.js` defines the classes. Each parse, setter and query encoding is one call to
//! the `__url` native, which lands in [`call`]. The `url` crate does the work, so
//! parsing and encoding follow the URL Standard as browsers do.

use serde_json::{Value, json};
use url::{Url, form_urlencoded, quirks};

/// Runs one `__url` op. Errors are the message of the `TypeError` the script sees.
pub(crate) fn call(op: &str, args: &[Value]) -> Result<Value, String> {
    let text = |i: usize| args.get(i).and_then(Value::as_str);
    match op {
        "parse" => parse(text(0).unwrap_or_default(), text(1)).map(|u| parts(&u)),
        "set" => {
            let (Some(href), Some(part), Some(value)) = (text(0), text(1), text(2)) else {
                return Err("URL: bad setter call".into());
            };
            let mut url = Url::parse(href).map_err(|e| format!("Invalid URL: {e}"))?;
            set(&mut url, part, value);
            Ok(parts(&url))
        }
        "query" => {
            let query = text(0).unwrap_or_default();
            let query = query.strip_prefix('?').unwrap_or(query);
            let pairs: Vec<Value> = form_urlencoded::parse(query.as_bytes())
                .map(|(k, v)| json!([k, v]))
                .collect();
            Ok(Value::Array(pairs))
        }
        "encode" => {
            let mut out = form_urlencoded::Serializer::new(String::new());
            for pair in args.first().and_then(Value::as_array).into_iter().flatten() {
                let item = |i: usize| pair.get(i).and_then(Value::as_str).unwrap_or_default();
                out.append_pair(item(0), item(1));
            }
            Ok(Value::String(out.finish()))
        }
        other => Err(format!("URL: unknown op {other}")),
    }
}

fn parse(input: &str, base: Option<&str>) -> Result<Url, String> {
    let invalid = |what: &str| format!("Invalid URL: {what}");
    match base {
        Some(base) => {
            let base = Url::parse(base).map_err(|_| invalid(base))?;
            base.join(input).map_err(|_| invalid(input))
        }
        None => Url::parse(input).map_err(|_| invalid(input)),
    }
}

/// A setter, as the URL Standard runs it: a value that does not fit leaves the URL as
/// it was.
fn set(url: &mut Url, part: &str, value: &str) {
    // Each setter's error only says the URL stayed as it was.
    let _ = match part {
        "protocol" => quirks::set_protocol(url, value),
        "username" => quirks::set_username(url, value),
        "password" => quirks::set_password(url, value),
        "host" => quirks::set_host(url, value),
        "hostname" => quirks::set_hostname(url, value),
        "port" => quirks::set_port(url, value),
        "pathname" => {
            quirks::set_pathname(url, value);
            Ok(())
        }
        "search" => {
            quirks::set_search(url, value);
            Ok(())
        }
        "hash" => {
            quirks::set_hash(url, value);
            Ok(())
        }
        _ => Ok(()),
    };
}

/// Every part a `URL` reads, as the URL Standard serializes it.
fn parts(url: &Url) -> Value {
    json!({
        "href": quirks::href(url),
        "origin": quirks::origin(url),
        "protocol": quirks::protocol(url),
        "username": quirks::username(url),
        "password": quirks::password(url),
        "host": quirks::host(url),
        "hostname": quirks::hostname(url),
        "port": quirks::port(url),
        "pathname": quirks::pathname(url),
        "search": quirks::search(url),
        "hash": quirks::hash(url),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_parses_against_a_base() {
        let base = "http://127.0.0.1:8740/r/abc/read/wiki/index.html";
        let url = call("parse", &[json!("kelp-coast.html#top"), json!(base)]).unwrap();
        assert_eq!(
            url["href"],
            "http://127.0.0.1:8740/r/abc/read/wiki/kelp-coast.html#top"
        );
        assert_eq!(url["origin"], "http://127.0.0.1:8740");
        assert_eq!(url["port"], "8740");
        assert_eq!(url["hash"], "#top");
        let err = call("parse", &[json!("not a url")]).unwrap_err();
        assert_eq!(err, "Invalid URL: not a url");
    }

    #[test]
    fn setters_follow_the_standard() {
        let href = json!("https://a.example/x?y=1");
        let url = call("set", &[href.clone(), json!("pathname"), json!("/b c")]).unwrap();
        assert_eq!(url["href"], "https://a.example/b%20c?y=1");
        // A port that does not fit leaves the URL as it was.
        let url = call("set", &[href, json!("port"), json!("x")]).unwrap();
        assert_eq!(url["href"], "https://a.example/x?y=1");
    }

    #[test]
    fn queries_decode_and_encode_as_forms() {
        let pairs = call("query", &[json!("?a=1&b=x+y&a=%C3%A9")]).unwrap();
        assert_eq!(pairs, json!([["a", "1"], ["b", "x y"], ["a", "é"]]));
        let text = call("encode", &[json!([["q", "a b&c"], ["n", "é"]])]).unwrap();
        assert_eq!(text, "q=a+b%26c&n=%C3%A9");
    }
}
