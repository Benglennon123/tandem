//! What a page has after a load fails. The app's problem page covers it, and Go back only
//! uncovers it, so the page before must still be there.

#![allow(clippy::expect_used)] // Test-only.

fn main() {
    #[cfg(target_os = "macos")]
    a_failed_load_keeps_the_page_before();
}

#[cfg(target_os = "macos")]
fn a_failed_load_keeps_the_page_before() {
    use std::sync::Arc;
    use std::sync::mpsc;

    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSDate, NSRunLoop};
    use tandem_webkit::{Store, WebEvent, WebPage};

    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main runs on the main thread");
    };
    let address = serve();
    let refused = {
        // A port that was free a moment ago, with nothing on it.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        format!("http://{}/", listener.local_addr().expect("an address"))
    };
    let view = NSView::init(NSView::alloc(mtm));
    let store = Store::in_memory(mtm);
    let (tell, events) = mpsc::channel();
    let page = WebPage::new(
        &view,
        &store,
        "0",
        "",
        Arc::new(move |event| {
            let _ = tell.send(event);
        }),
    );
    let wait_for = |wanted: &dyn Fn(&WebEvent) -> bool| {
        for _ in 0..300 {
            if events.try_iter().any(|event| wanted(&event)) {
                return;
            }
            let soon = NSDate::dateWithTimeIntervalSinceNow(0.1);
            NSRunLoop::currentRunLoop().runUntilDate(&soon);
        }
        panic!("the event never came");
    };
    let came = |event: &WebEvent| *event == WebEvent::Committed;

    page.load(&address);
    wait_for(&came);
    page.load(&refused);
    wait_for(&|event| matches!(event, WebEvent::LoadFailed { url, .. } if *url == refused));
    assert_eq!(page.url().as_deref(), Some(address.as_str()));

    // Try again on an address that answers now.
    page.load(&address);
    wait_for(&came);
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
