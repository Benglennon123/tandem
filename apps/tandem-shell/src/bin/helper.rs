//! `tandem-shell-helper`: the CEF subprocess executable.
//!
//! Chromium starts renderer, GPU and utility processes from this binary. On macOS it
//! must live in the app bundle at
//! `Contents/Frameworks/tandem-shell Helper*.app/Contents/MacOS/`. `just shell` puts it
//! there.

fn main() -> anyhow::Result<()> {
    let code = tandem_engine_cef::runtime::run_helper()?;
    std::process::exit(code);
}
