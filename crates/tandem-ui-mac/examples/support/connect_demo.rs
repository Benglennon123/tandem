//! A scratch Mac with each kind of agent app on it: Claude Code connected, Claude Desktop
//! not yet, Codex with a config that does not parse, and no Cursor. Never the human's.

use std::path::Path;

use tandem_connect::{Bridge, Client, Env, Setup};

/// The scratch Mac, in `dir`.
pub(crate) fn setup(dir: &Path) -> anyhow::Result<Setup> {
    let command = dir.join("tandem.app/Contents/MacOS/tandem-mcp");
    let home = dir.join("home");
    let mut env = Env::new(home.clone());
    env.apps = vec![dir.join("Applications")];
    for folder in [
        dir.join("tandem.app/Contents/MacOS"),
        dir.join("Applications/Claude.app"),
        env.codex.clone(),
    ] {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&command, "")?;
    std::fs::write(home.join(".claude.json"), "{}")?;
    std::fs::write(env.codex.join("config.toml"), "model = ")?;
    let bridge = Bridge::at(command, None)?;
    Client::ClaudeCode.connect(&env, &bridge)?;
    Ok(Setup {
        env,
        bridge: Ok(bridge),
    })
}
