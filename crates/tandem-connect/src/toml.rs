//! tandem's entry in Codex's TOML config, under `mcp_servers`.
//!
//! Edited with `toml_edit`, which keeps comments, order and spacing, and reads every
//! way TOML has to write a table. Adding a second one by hand would break the file.

use toml_edit::{Array, DocumentMut, Item, Table, TableLike, value};

use super::{Entry, SERVER_NAME};

const SERVERS: &str = "mcp_servers";

/// tandem's entry in `config`, if it has one. The error says what is wrong with the file.
pub(crate) fn read(config: &str) -> Result<Option<Entry>, String> {
    let doc = parse(config)?;
    let servers = doc.get(SERVERS).and_then(Item::as_table_like);
    let Some(entry) = servers.and_then(|s| s.get(SERVER_NAME)) else {
        return Ok(None);
    };
    let get = |key: &str| entry.as_table_like().and_then(|t| t.get(key));
    let args = get("args").and_then(Item::as_array);
    Ok(Some(Entry {
        command: get("command")
            .and_then(Item::as_str)
            .unwrap_or_default()
            .to_owned(),
        args: args
            .into_iter()
            .flatten()
            .map(|a| a.as_str().unwrap_or_default().to_owned())
            .collect(),
        enabled: get("enabled").and_then(Item::as_bool) != Some(false),
    }))
}

/// `config` with tandem's entry running `command` with `args`. What else the entry
/// holds, such as the tools the human approved, is kept.
pub(crate) fn write(config: &str, command: &str, args: &[String]) -> Result<String, String> {
    let mut doc = parse(config)?;
    let mut missing = Table::new();
    missing.set_implicit(true);
    let servers = doc
        .entry(SERVERS)
        .or_insert(Item::Table(missing))
        .as_table_like_mut()
        .ok_or_else(|| format!("{SERVERS} in it is not a table"))?;
    if servers.get(SERVER_NAME).is_none_or(|t| !t.is_table_like()) {
        servers.insert(SERVER_NAME, Item::Table(Table::new()));
    }
    let entry: &mut dyn TableLike = servers
        .get_mut(SERVER_NAME)
        .and_then(Item::as_table_like_mut)
        .ok_or("tandem could not edit it safely")?;
    for key in ["enabled", "url", "bearer_token_env_var", "http_headers"] {
        entry.remove(key);
    }
    entry.insert("command", value(command));
    entry.insert("args", value(args.iter().collect::<Array>()));
    Ok(doc.to_string())
}

fn parse(config: &str) -> Result<DocumentMut, String> {
    config
        .parse()
        .map_err(|_| "it is not valid TOML".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(config: &str) -> String {
        let out = write(config, "/new/tandem-mcp", &[]).unwrap();
        let entry = read(&out).unwrap().unwrap();
        assert_eq!(entry.command, "/new/tandem-mcp");
        assert!(entry.enabled);
        out
    }

    #[test]
    fn an_entry_is_appended() {
        assert_eq!(
            set("# mine\nmodel = \"o3\"\n"),
            "# mine\nmodel = \"o3\"\n\n[mcp_servers.tandem]\ncommand = \"/new/tandem-mcp\"\nargs = []\n"
        );
        assert_eq!(
            set(""),
            "[mcp_servers.tandem]\ncommand = \"/new/tandem-mcp\"\nargs = []\n"
        );
    }

    #[test]
    fn an_entry_goes_after_the_other_servers_and_moves_nothing() {
        let config = "model = \"o3\"\n\n[mcp_servers.posthog]\nurl = \"https://x\" # keep\n\n[projects.\"/a\"]\ntrust_level = \"trusted\"\n";
        let out = set(config);
        for line in config.lines() {
            assert!(out.contains(line), "{line}");
        }
        assert_eq!(out.matches("[mcp_servers.tandem]").count(), 1);
    }

    #[test]
    fn an_old_entry_is_updated_and_keeps_its_tools() {
        let config = "[mcp_servers.tandem]\ncommand = \"/old\"\nargs = [\n  \"x\",\n]\nenabled = false\nstartup_timeout_sec = 40\n\n[mcp_servers.tandem.tools.execute]\napproval_mode = \"approve\"\n\n[mcp_servers.other]\ncommand = \"y\"\n";
        assert!(!read(config).unwrap().unwrap().enabled);
        let out = set(config);
        assert_eq!(
            out,
            "[mcp_servers.tandem]\ncommand = \"/new/tandem-mcp\"\nargs = []\nstartup_timeout_sec = 40\n\n[mcp_servers.tandem.tools.execute]\napproval_mode = \"approve\"\n\n[mcp_servers.other]\ncommand = \"y\"\n"
        );
        assert_eq!(set(&out), out, "a second write changes nothing");
    }

    #[test]
    fn every_way_to_write_a_table_is_read() {
        for config in [
            "mcp_servers = { tandem = { command = \"/old\" }, other = { command = \"y\" } }\n",
            "[mcp_servers]\ntandem = { command = \"/old\" }\nother.command = \"y\"\n",
            "[mcp_servers.\"tandem\"]\ncommand = \"/old\"\n\n[mcp_servers.other]\ncommand = \"y\"\n",
        ] {
            assert_eq!(read(config).unwrap().unwrap().command, "/old");
            let out = set(config);
            assert!(!out.contains("/old"), "{out}");
            assert!(out.contains("\"y\""), "{out}");
        }
    }

    #[test]
    fn a_config_in_another_shape_is_refused() {
        assert!(write("a = = 1", "/a", &[]).is_err());
        assert!(write("mcp_servers = 3", "/a", &[]).is_err());
    }
}
