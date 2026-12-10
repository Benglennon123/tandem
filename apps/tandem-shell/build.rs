//! Links the app and its helper to the CEF framework at launch, on macOS.
//!
//! The cef crate loads the framework with `dlopen` from `main`. By then libSystem
//! is up, and dyld no longer lets the kernel apply the framework's fixups as pages
//! come in. It applies them itself, which dirties all 12 MB of the framework's
//! `__DATA_CONST` in every process: each renderer, the GPU process and each
//! utility. Linked at launch, dyld hands the fixups to the kernel, the pages stay
//! clean and shared, and the later `dlopen` finds the framework already loaded.
//! Chrome's own renderer helpers link it this way. See docs/performance.md.
//!
//! The framework is found as the bundle script finds it, under `CEF_PATH`. Without
//! it the binaries still work, through `dlopen` alone.
//!
//! Also builds the small library that starts the sandbox in a helper, which the helper
//! links ahead of the framework. See `sandbox/sandbox.c` and ADR 0075.

// Cargo reads a build script's instructions from its stdout.
#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};

/// The framework's directory name.
const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=CEF_PATH");
    let cef = std::env::var_os("CARGO_FEATURE_CEF").is_some();
    let macos = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    if !cef || !macos {
        return;
    }
    if let Err(error) = build_sandbox_library() {
        println!("cargo::error=could not build the sandbox library: {error}");
        return;
    }
    let Some(root) = std::env::var_os("CEF_PATH").map(PathBuf::from) else {
        println!("cargo::warning=CEF_PATH is not set, so CEF loads with dlopen alone");
        return;
    };
    let Some(dir) = framework_dir(&root) else {
        // cef-dll-sys may download the framework into CEF_PATH in this same build.
        // Run again once it changes, or every build while it does not exist, so the
        // next build links it. The bundle script builds again when that happens.
        println!("cargo::rerun-if-changed={}", root.display());
        println!(
            "cargo::warning=no {FRAMEWORK} under {}, so CEF loads with dlopen alone",
            root.display()
        );
        return;
    };
    println!("cargo::rustc-link-arg-bins=-F{}", dir.display());
    // Needed, since the binaries call no framework symbol directly. The linker would
    // drop an unused framework.
    println!("cargo::rustc-link-arg-bins=-Wl,-needed_framework,Chromium Embedded Framework");
}

/// The sandbox library's file name, in the bundle's `Contents/Frameworks`.
const SANDBOX_LIBRARY: &str = "libtandem_sandbox.dylib";

/// Compiles `sandbox/sandbox.c` into the target directory, beside the binaries, where
/// the bundle script picks it up.
fn build_sandbox_library() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=sandbox");
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    let library = out.join(SANDBOX_LIBRARY);
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64".to_owned(),
        other => other.to_owned(),
    };
    let status = std::process::Command::new("xcrun")
        .args(["clang", "-dynamiclib", "-std=c11", "-Os", "-Wall", "-Wextra"])
        .args(["-Werror", "-fvisibility=hidden", "-mmacosx-version-min=11.0"])
        .args(["-arch", &arch])
        // Helpers sit at Contents/Frameworks/<helper>.app/Contents/MacOS.
        .args(["-install_name", &format!("@executable_path/../../../{SANDBOX_LIBRARY}")])
        .args(["sandbox/sandbox.c", "sandbox/libcef_sandbox.tbd", "-o"])
        .arg(&library)
        .status()?;
    if !status.success() {
        return Err(format!("clang ended with {status}").into());
    }
    println!("cargo::rustc-link-search=native={}", out.display());
    // OUT_DIR is <target>/<profile>/build/<package>/out.
    let profile = out
        .ancestors()
        .nth(3)
        .ok_or("OUT_DIR has no target directory")?;
    std::fs::copy(&library, profile.join(SANDBOX_LIBRARY))?;
    Ok(())
}

/// The directory holding the framework: `root` itself, or the newest
/// `<version>/cef_macos_<arch>` under it, as cef-dll-sys lays it out.
fn framework_dir(root: &Path) -> Option<PathBuf> {
    if root.join(FRAMEWORK).is_dir() {
        return Some(root.to_path_buf());
    }
    let mut found: Vec<PathBuf> = children(root)
        .flat_map(|version| children(&version).collect::<Vec<_>>())
        .filter(|dir| dir.join(FRAMEWORK).is_dir())
        .collect();
    found.sort_by_key(|dir| version_key(dir));
    found.pop()
}

/// The directories inside `dir`.
fn children(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
}

/// Sorts `156.0.31/cef_macos_aarch64` by its numeric version, like `sort -V`.
fn version_key(dir: &Path) -> Vec<u64> {
    dir.parent()
        .and_then(Path::file_name)
        .map(|name| {
            name.to_string_lossy()
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|part| part.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}
