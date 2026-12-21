//! tandem's entry in a JSON config's `mcpServers`.
//!
//! The entry is spliced into the text, so every other byte stays: key order, spacing
//! and numbers. Agent apps keep far more than MCP servers in these files. The result
//! is parsed again and compared before it is returned.

use std::ops::Range;

use serde_json::{Map, Value};

use super::{Entry, SERVER_NAME};

const SERVERS: &str = "mcpServers";

/// tandem's entry in `config`, if it has one. The error says what is wrong with the file.
pub(crate) fn read(config: &str) -> Result<Option<Entry>, String> {
    let root = parse(config)?;
    let Some(entry) = root.get(SERVERS).and_then(|s| s.get(SERVER_NAME)) else {
        return Ok(None);
    };
    let args = entry.get("args").and_then(Value::as_array);
    Ok(Some(Entry {
        command: entry["command"].as_str().unwrap_or_default().to_owned(),
        args: args
            .into_iter()
            .flatten()
            .map(|a| a.as_str().unwrap_or_default().to_owned())
            .collect(),
        enabled: entry["disabled"] != true,
    }))
}

/// `config` with tandem's entry running `command` with `args`. What else the entry
/// holds, such as `env`, is kept. `typed` names the transport, as Claude Code does.
pub(crate) fn write(
    config: &str,
    command: &str,
    args: &[String],
    typed: bool,
) -> Result<String, String> {
    let root = parse(config)?;
    let servers = match root.get(SERVERS) {
        None => None,
        Some(Value::Object(servers)) => Some(servers),
        Some(_) => return Err(format!("{SERVERS} in it is not an object")),
    };
    let old = servers.and_then(|s| s.get(SERVER_NAME));
    let mut entry = old.and_then(Value::as_object).cloned().unwrap_or_default();
    for key in ["disabled", "url", "headers"] {
        entry.remove(key);
    }
    entry.insert("command".into(), command.into());
    entry.insert("args".into(), args.into());
    if typed || entry.contains_key("type") {
        entry.insert("type".into(), "stdio".into());
    }

    let mut wanted = root.clone();
    wanted[SERVERS][SERVER_NAME] = Value::Object(entry.clone());
    let config = if config.trim().is_empty() {
        "{}\n"
    } else {
        config
    };
    let out = splice(config, servers.is_some(), Value::Object(entry))
        .filter(|out| serde_json::from_str::<Value>(out).is_ok_and(|v| v == wanted));
    out.ok_or_else(|| "tandem could not edit it safely".to_owned())
}

/// The file's root object. An empty file is an empty object.
fn parse(config: &str) -> Result<Value, String> {
    if config.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    match serde_json::from_str(config) {
        Ok(root @ Value::Object(_)) => Ok(root),
        Ok(_) => Err("it is not a JSON object".into()),
        Err(_) => Err("it is not valid JSON".into()),
    }
}

/// Puts `entry` in `text`, a valid JSON object.
fn splice(text: &str, has_servers: bool, entry: Value) -> Option<String> {
    let root = Object::read(text, text.find('{')?)?;
    if !has_servers {
        return root.set(SERVERS, &serde_json::json!({ SERVER_NAME: entry }), "  ");
    }
    let servers = Object::read(text, root.find(SERVERS)?.value.start)?;
    servers.set(SERVER_NAME, &entry, root.unit().unwrap_or("  "))
}

/// One member of an object: where its key starts and where its value is.
struct Member {
    key: String,
    start: usize,
    value: Range<usize>,
}

/// An object in valid JSON text, by where its parts are.
struct Object<'a> {
    text: &'a str,
    open: usize,
    close: usize,
    members: Vec<Member>,
}

impl<'a> Object<'a> {
    /// The object whose `{` is at `open`.
    fn read(text: &'a str, open: usize) -> Option<Self> {
        let bytes = text.as_bytes();
        let mut members = Vec::new();
        let mut at = open + 1;
        loop {
            at = skip_space(bytes, at);
            match bytes.get(at)? {
                b'}' => break,
                b',' => at += 1,
                b'"' => {
                    let start = at;
                    let end = string_end(bytes, at)?;
                    let key = serde_json::from_str(&text[start..end]).ok()?;
                    at = skip_space(bytes, end);
                    if bytes.get(at) != Some(&b':') {
                        return None;
                    }
                    let from = skip_space(bytes, at + 1);
                    at = value_end(bytes, from)?;
                    let value = from..at;
                    members.push(Member { key, start, value });
                }
                _ => return None,
            }
        }
        Some(Self {
            text,
            open,
            close: at,
            members,
        })
    }

    /// The member named `key`. Of two, the last, which is the one parsers keep.
    fn find(&self, key: &str) -> Option<&Member> {
        self.members.iter().rfind(|m| m.key == key)
    }

    /// How its members are indented, when they sit on lines of their own.
    fn unit(&self) -> Option<&'a str> {
        let first = self.members.first()?;
        let before = &self.text[self.open + 1..first.start];
        before
            .contains('\n')
            .then(|| indent(self.text, first.start))
    }

    /// The text with `key` set to `value`, laid out as its neighbours are. `unit` is
    /// one level of indentation.
    fn set(&self, key: &str, value: &Value, unit: &str) -> Option<String> {
        let text = self.text;
        let unit = if unit.is_empty() { "  " } else { unit };
        let put = |range: Range<usize>, new: &str| {
            Some(format!(
                "{}{new}{}",
                &text[..range.start],
                &text[range.end..]
            ))
        };
        let name = Value::from(key);
        let Some(last) = self.members.last() else {
            let outer = indent(text, self.open);
            let inner = format!("{outer}{unit}");
            let value = pretty(value, &inner, unit)?;
            let new = format!("{{\n{inner}{name}: {value}\n{outer}}}");
            return put(self.open..self.close + 1, &new);
        };
        let lines = self.unit();
        let value = match lines {
            Some(inner) => pretty(value, inner, unit)?,
            None => value.to_string(),
        };
        if let Some(old) = self.find(key) {
            return put(old.value.clone(), &value);
        }
        let gap = lines.map_or_else(|| " ".to_owned(), |inner| format!("\n{inner}"));
        let end = last.value.end;
        put(end..end, &format!(",{gap}{name}: {value}"))
    }
}

/// `value` over several lines, each after the first starting with `outer`.
fn pretty(value: &Value, outer: &str, unit: &str) -> Option<String> {
    use serde::Serialize as _;
    let mut out = Vec::new();
    let format = serde_json::ser::PrettyFormatter::with_indent(unit.as_bytes());
    let mut writer = serde_json::Serializer::with_formatter(&mut out, format);
    value.serialize(&mut writer).ok()?;
    let text = String::from_utf8(out).ok()?;
    Some(text.replace('\n', &format!("\n{outer}")))
}

/// The whitespace that starts the line holding `at`.
fn indent(text: &str, at: usize) -> &str {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[line..at];
    &rest[..rest.len() - rest.trim_start_matches([' ', '\t']).len()]
}

fn skip_space(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// Just past the string whose opening quote is at `at`.
fn string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    loop {
        match bytes.get(i)? {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
}

/// Just past the value that starts at `at`.
fn value_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at;
    let mut depth = 0_usize;
    loop {
        match bytes.get(i)? {
            b'"' => i = string_end(bytes, i)?,
            b'{' | b'[' => {
                depth += 1;
                i += 1;
                continue;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                i += 1;
            }
            _ if depth > 0 => {
                i += 1;
                continue;
            }
            _ => {
                while !matches!(
                    bytes.get(i)?,
                    b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'
                ) {
                    i += 1;
                }
            }
        }
        if depth == 0 {
            return Some(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(config: &str) -> String {
        write(config, "/new/tandem-mcp", &[], false).unwrap()
    }

    #[test]
    fn an_entry_joins_the_others_and_nothing_else_moves() {
        let config = "{\n    \"zeta\": 1.10,\n    \"mcpServers\": {\n        \"other\": { \"command\": \"x\" }\n    },\n    \"alpha\": [1,2]\n}";
        assert_eq!(
            set(config),
            "{\n    \"zeta\": 1.10,\n    \"mcpServers\": {\n        \"other\": { \"command\": \"x\" },\n        \"tandem\": {\n            \"args\": [],\n            \"command\": \"/new/tandem-mcp\"\n        }\n    },\n    \"alpha\": [1,2]\n}"
        );
    }

    #[test]
    fn servers_are_added_when_missing() {
        assert_eq!(
            set("{\n  \"a\": \"}{\\\"\"\n}\n"),
            "{\n  \"a\": \"}{\\\"\",\n  \"mcpServers\": {\n    \"tandem\": {\n      \"args\": [],\n      \"command\": \"/new/tandem-mcp\"\n    }\n  }\n}\n"
        );
        assert_eq!(
            set("{\"a\":[{}],\"mcpServers\":{}}").lines().count(),
            6,
            "an empty object opens up"
        );
        assert_eq!(
            set("{\"a\":true}"),
            "{\"a\":true, \"mcpServers\": {\"tandem\":{\"args\":[],\"command\":\"/new/tandem-mcp\"}}}"
        );
    }

    #[test]
    fn an_empty_file_becomes_a_config() {
        for empty in ["", " \n", "{}"] {
            let entry = read(&set(empty)).unwrap().unwrap();
            assert_eq!(entry.command, "/new/tandem-mcp");
        }
    }

    #[test]
    fn an_old_entry_is_updated_and_keeps_its_own_settings() {
        let config = r#"{"mcpServers":{"tandem":{"command":"/old","env":{"A":"1"},"disabled":true},"other":{"command":"x"}}}"#;
        assert!(!read(config).unwrap().unwrap().enabled);
        let out = set(config);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["env"]["A"], "1");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        let entry = read(&out).unwrap().unwrap();
        assert_eq!(entry.command, "/new/tandem-mcp");
        assert!(entry.enabled);
        assert_eq!(set(&out), out, "a second write changes nothing");
    }

    #[test]
    fn a_remote_entry_becomes_a_command() {
        let config = r#"{"mcpServers":{"tandem":{"type":"http","url":"http://x"}}}"#;
        assert_eq!(read(config).unwrap().unwrap().command, "");
        let v: Value = serde_json::from_str(&set(config)).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["type"], "stdio");
        assert!(v["mcpServers"]["tandem"].get("url").is_none());
    }

    #[test]
    fn claude_code_gets_the_transport_named() {
        let out = write("", "/a", &["--socket".into(), "/s".into()], true).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["type"], "stdio");
        assert_eq!(read(&out).unwrap().unwrap().args, ["--socket", "/s"]);
    }

    #[test]
    fn a_config_in_another_shape_is_refused() {
        for bad in ["{not json", "[]", "{\"mcpServers\":[]}", "{ // note\n}"] {
            assert!(write(bad, "/a", &[], false).is_err(), "{bad}");
        }
    }
}
