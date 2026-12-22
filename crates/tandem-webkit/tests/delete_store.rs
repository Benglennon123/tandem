//! Deleting a space's store as the first thing WebKit does, as at the launch after the
//! space was deleted. WebKit crashes there unless something started it before. A crash
//! fails this test.

fn main() {
    #[cfg(target_os = "macos")]
    delete_first();
}

#[cfg(target_os = "macos")]
fn delete_first() {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        unreachable!("main runs on the main thread");
    };
    let root = std::env::temp_dir().join("tandem-webkit-delete-store");
    tandem_webkit::Store::delete(&root, tandem_core::SessionId::new(), mtm);
    // WebKit does the work, and crashed, after the call returns.
    let soon = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(1.0);
    objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(&soon);
}
