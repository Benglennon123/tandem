//! Editing MCP configs as text: the `mcpServers` object in JSON, and Codex's
//! `[mcp_servers.*]` tables in TOML. Pure string in, string out.

use serde_json::{Map, Value};

use super::SERVER_NAME;

/// Returns `config` with `mcpServers.tandem` set to `entry`. Everything else is kept.
/// The error says why the config was left alone.
pub fn upsert_json_entry(config: &str, entry: Value) -> Result<String, String> {
    let mut root = parse(config)?;
    let servers = root
        .as_object_mut()
        .ok_or("the config is not a JSON object")?
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or("mcpServers is not a JSON object")?;
    servers.insert(SERVER_NAME.to_owned(), entry);
    format(&root)
}

/// Returns `config` without `mcpServers.tandem`, or `None` when it had none.
pub fn remove_json_entry(config: &str) -> Result<Option<String>, String> {
    if config.trim().is_empty() {
        return Ok(None);
    }
    let mut root = parse(config)?;
    let removed = root
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|servers| servers.remove(SERVER_NAME));
    match removed {
        Some(_) => format(&root).map(Some),
        None => Ok(None),
    }
}

fn parse(config: &str) -> Result<Value, String> {
    if config.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    serde_json::from_str(config).map_err(|_| "the config is not valid JSON".to_owned())
}

fn format(root: &Value) -> Result<String, String> {
    let mut out = serde_json::to_string_pretty(root).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

/// The Codex `[mcp_servers.tandem]` table.
#[must_use]
pub fn codex_section(command: &str, args: &[String]) -> String {
    // A JSON string is a valid TOML basic string.
    let quote = |s: &str| Value::String(s.to_owned()).to_string();
    let args: Vec<String> = args.iter().map(|a| quote(a)).collect();
    format!(
        "[mcp_servers.{SERVER_NAME}]\ncommand = {}\nargs = [{}]\n",
        quote(command),
        args.join(", ")
    )
}

/// True for the header of tandem's table or one of its subtables, such as
/// `[mcp_servers.tandem.env]`.
fn is_tandem_header(line: &str) -> bool {
    let header = format!("[mcp_servers.{SERVER_NAME}");
    line.strip_prefix(&header)
        .is_some_and(|rest| rest.starts_with(']') || rest.starts_with('.'))
}

/// Splits `config` into the lines outside tandem's tables, and whether it had one.
/// Each table runs until the next line that starts a table.
fn without_tandem(config: &str) -> (Vec<&str>, bool) {
    let mut kept = Vec::new();
    let mut found = false;
    let mut skipping = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            skipping = is_tandem_header(trimmed);
            found |= skipping;
        }
        if !skipping {
            kept.push(line);
        }
    }
    (kept, found)
}

/// Replaces tandem's table in `config` with `section`, where it was, or appends it.
#[must_use]
pub fn upsert_toml_section(config: &str, section: &str) -> String {
    let mut out = String::new();
    let mut placed = false;
    let mut skipping = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            skipping = is_tandem_header(trimmed);
            if skipping && !placed {
                out.push_str(section);
                out.push('\n');
                placed = true;
            }
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !placed {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(section);
    }
    out
}

/// Returns `config` without tandem's table, or `None` when it had none.
#[must_use]
pub fn remove_toml_section(config: &str) -> Option<String> {
    let (kept, found) = without_tandem(config);
    if !found {
        return None;
    }
    let mut out = kept.join("\n").trim_end().to_owned();
    if !out.is_empty() {
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(command: &str) -> Value {
        json!({ "command": command, "args": [] })
    }

    #[test]
    fn json_entry_is_added_and_others_kept() {
        let config = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#;
        let out = upsert_json_entry(config, entry("/a/tandem-mcp")).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/a/tandem-mcp");
    }

    #[test]
    fn json_entry_replaces_an_old_tandem() {
        let config = r#"{"mcpServers":{"tandem":{"command":"/old"}}}"#;
        let out = upsert_json_entry(config, entry("/new")).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/new");
    }

    #[test]
    fn empty_json_config_is_created() {
        let out = upsert_json_entry("", entry("/a")).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["mcpServers"]["tandem"]["command"], "/a");
    }

    #[test]
    fn broken_json_is_not_touched() {
        assert!(upsert_json_entry("{not json", entry("/a")).is_err());
        assert!(upsert_json_entry("[]", entry("/a")).is_err());
        assert!(remove_json_entry("{not json").is_err());
    }

    #[test]
    fn json_entry_is_removed() {
        let config = r#"{"mcpServers":{"tandem":{"command":"/a"},"other":{"command":"x"}}}"#;
        let out = remove_json_entry(config).unwrap().unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert!(v["mcpServers"]["tandem"].is_null());
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(remove_json_entry(&out).unwrap(), None);
        assert_eq!(remove_json_entry("").unwrap(), None);
    }

    #[test]
    fn toml_section_is_appended() {
        let section = codex_section("/a/tandem-mcp", &[]);
        let out = upsert_toml_section("model = \"o3\"\n", &section);
        assert_eq!(
            out,
            "model = \"o3\"\n\n[mcp_servers.tandem]\ncommand = \"/a/tandem-mcp\"\nargs = []\n"
        );
    }

    #[test]
    fn toml_section_is_replaced_in_place() {
        let config = "[mcp_servers.tandem]\ncommand = \"/old\"\nargs = []\n\n[mcp_servers.tandem.env]\nA = \"1\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let section = codex_section("/new", &["--socket".into(), "/s".into()]);
        let out = upsert_toml_section(config, &section);
        assert!(out.starts_with(
            "[mcp_servers.tandem]\ncommand = \"/new\"\nargs = [\"--socket\", \"/s\"]\n"
        ));
        assert!(!out.contains("/old"));
        assert!(!out.contains("A = \"1\""));
        assert!(out.contains("[mcp_servers.other]\ncommand = \"x\"\n"));
    }

    #[test]
    fn toml_section_is_removed_with_its_subtables() {
        let config = "model = \"o3\"\n\n[mcp_servers.tandem]\ncommand = \"/a\"\n\n[mcp_servers.tandem.env]\nA = \"1\"\n\n[mcp_servers.tandemx]\ncommand = \"y\"\n";
        let out = remove_toml_section(config).unwrap();
        assert_eq!(
            out,
            "model = \"o3\"\n\n[mcp_servers.tandemx]\ncommand = \"y\"\n"
        );
        assert_eq!(remove_toml_section(&out), None);
    }
}
