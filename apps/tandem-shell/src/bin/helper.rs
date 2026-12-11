//! `tandem-shell-helper`: the CEF subprocess executable.
//!
//! Chromium starts renderer, GPU and utility processes from this binary. On macOS it
//! must live in the app bundle at
//! `Contents/Frameworks/tandem-shell Helper*.app/Contents/MacOS/`. `just shell` puts it
//! there.
//!
//! On macOS the process is already sandboxed when `main` starts. See [`sandbox`].

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    sandbox::tandem_sandbox_check();
    let code = tandem_engine_cef::runtime::run_helper()?;
    std::process::exit(code);
}

/// The library that starts Chromium's sandbox before any other code in the process,
/// `apps/tandem-shell/sandbox/sandbox.c`. It must be the first library the helper
/// links, and a `#[link]` here comes before every dependency's. The bundle script
/// checks the order. See ADR 0075.
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "declares the one C function of the sandbox library"
)]
mod sandbox {
    #[link(name = "tandem_sandbox", kind = "dylib")]
    unsafe extern "C" {
        /// Returns if the sandbox library ran. Ends the process if it did not.
        pub(super) safe fn tandem_sandbox_check();
    }
}
