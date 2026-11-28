//! The V8 platform, set up once per process.
//!
//! V8 aborts if its platform is initialized twice. The light engine runs page scripts
//! and code mode runs agent code, both on V8 in the same process, so both call [`init`]
//! here instead of initializing V8 themselves.
//!
//! Everything sits behind the `v8` feature. Without it the crate is empty.

#![cfg(feature = "v8")]

use std::sync::Once;

pub use v8;

static INIT: Once = Once::new();

/// Initializes the V8 platform once per process. Safe to call repeatedly and from any thread.
pub fn init() {
    INIT.call_once(|| {
        let platform = v8::new_default_platform(0, false).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}
