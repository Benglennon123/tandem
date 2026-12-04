//! Reads where every permission stands and logs it. Shows no prompt and no window.
//!
//! `cargo run -p tandem-access --example check`

#[cfg(target_os = "macos")]
fn main() {
    use std::cell::Cell;
    use std::rc::Rc;

    use objc2_foundation::{NSDate, NSRunLoop};
    use tandem_access::{Access, check};

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let left = Rc::new(Cell::new(Access::ALL.len()));
    for access in Access::ALL {
        let left = Rc::clone(&left);
        check(access, move |state| {
            tracing::info!(?access, ?state, "permission");
            left.set(left.get() - 1);
        });
    }
    let run_loop = NSRunLoop::currentRunLoop();
    for _ in 0..50 {
        if left.get() == 0 {
            break;
        }
        run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.1));
    }
    tracing::info!(unanswered = left.get(), "done");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    tracing::error!("the check example runs on macOS only");
}
