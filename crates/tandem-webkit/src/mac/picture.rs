//! Fetches a small picture a page names, such as its icon or a song's cover, without the
//! page's cookies.

use block2::RcBlock;
use objc2::AnyThread as _;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSString, NSURL, NSURLResponse, NSURLSession,
    NSURLSessionConfiguration,
};

/// Largest file read, in bytes.
const LARGEST: usize = 512 * 1024;

/// Fetches the picture at `href` as PNG bytes, or `None` if there is none to have. `done`
/// may run on any thread.
pub(super) fn fetch(href: &str, done: impl Fn(Option<Vec<u8>>) + Send + Sync + 'static) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(href)) else {
        done(None);
        return;
    };
    let answer = RcBlock::new(
        move |data: *mut NSData, _response: *mut NSURLResponse, _error: *mut NSError| {
            // SAFETY: the session passes null or live data.
            done(unsafe { data.as_ref() }.and_then(png));
        },
    );
    // Ephemeral: no cookies sent, nothing kept on disk.
    let session = NSURLSession::sessionWithConfiguration(
        &NSURLSessionConfiguration::ephemeralSessionConfiguration(),
    );
    // SAFETY: the block may run on any thread, and holds only Send and Sync values.
    unsafe { session.dataTaskWithURL_completionHandler(&url, &answer) }.resume();
    session.finishTasksAndInvalidate();
}

fn png(data: &NSData) -> Option<Vec<u8>> {
    if data.len() > LARGEST {
        return None;
    }
    let image = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), data)?;
    // SAFETY: no properties, so none has a wrong type.
    let png = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(png.to_vec())
}
