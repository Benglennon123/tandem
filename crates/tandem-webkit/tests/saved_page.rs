//! What a page saves as its tab unloads. A page that was never shown has loaded nothing,
//! and saving that brought the tab back blank, with nothing to reload.

#![allow(clippy::expect_used)] // Test-only.

fn main() {
    #[cfg(target_os = "macos")]
    save_and_restore();
}

#[cfg(target_os = "macos")]
fn save_and_restore() {
    use std::sync::Arc;

    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSDate, NSRunLoop};
    use tandem_webkit::{Store, WebPage};

    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main runs on the main thread");
    };
    let address = serve();
    let view = NSView::init(NSView::alloc(mtm));
    let store = Store::in_memory(mtm);
    let page = || WebPage::new(&view, &store, "0", "", Arc::new(|_| {}));
    let wait_for_load = |page: &WebPage| {
        for _ in 0..300 {
            if page.has_loaded() {
                return;
            }
            let soon = NSDate::dateWithTimeIntervalSinceNow(0.1);
            NSRunLoop::currentRunLoop().runUntilDate(&soon);
        }
        panic!("the page never loaded");
    };

    let first = page();
    assert!(first.save().is_none(), "nothing loaded, nothing to save");
    first.load(&address);
    wait_for_load(&first);
    let saved = first.save().expect("a loaded page saves");
    drop(first);

    let second = page();
    second.restore(&saved);
    wait_for_load(&second);
    assert_eq!(second.url().as_deref(), Some(address.as_str()));
}

/// Serves one small page on this Mac, and returns its address.
#[cfg(target_os = "macos")]
fn serve() -> String {
    use std::io::{Read as _, Write as _};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}/", listener.local_addr().expect("an address"));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            );
        }
    });
    address
}
