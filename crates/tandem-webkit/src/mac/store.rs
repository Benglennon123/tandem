//! Where WebKit keeps a page's cookies, storage and FairPlay keys.

use std::path::Path;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_foundation::{NSError, NSString, NSUUID};
use objc2_web_kit::WKWebsiteDataStore;
use tandem_core::SessionId;

use crate::store_id::store_id;

/// One WebKit data store.
#[derive(Debug, Clone)]
pub struct Store(pub(super) Retained<WKWebsiteDataStore>);

impl Store {
    /// The on-disk store of a space's profile. `None` before macOS 14.
    #[must_use]
    pub fn named(root: &Path, session: Option<SessionId>, mtm: MainThreadMarker) -> Option<Self> {
        if !super::supported() {
            return None;
        }
        let id = uuid(root, session)?;
        // SAFETY: a valid UUID, on the main thread, on macOS 14 or later.
        Some(Self(unsafe {
            WKWebsiteDataStore::dataStoreForIdentifier(&id, mtm)
        }))
    }

    /// A store in memory. Dropping the last page that uses it forgets everything.
    #[must_use]
    pub fn in_memory(mtm: MainThreadMarker) -> Self {
        // SAFETY: on the main thread.
        Self(unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) })
    }

    /// Deletes a dropped space's store from disk. Call before any page uses it.
    pub fn delete(root: &Path, session: SessionId, mtm: MainThreadMarker) {
        if !super::supported() {
            return;
        }
        let Some(id) = uuid(root, Some(session)) else {
            return;
        };
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: WebKit passes null or a live error.
            if let Some(error) = unsafe { error.as_ref() } {
                tracing::warn!(code = error.code(), %session, "webkit data was not deleted");
            }
        });
        // At launch nothing has used WebKit yet, and removing a store does not start it:
        // it crashes. Making any store does.
        let _started = Self::in_memory(mtm);
        // SAFETY: a valid UUID, on the main thread, on macOS 14 or later.
        unsafe {
            WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&id, &done, mtm);
        }
    }
}

fn uuid(root: &Path, session: Option<SessionId>) -> Option<Retained<NSUUID>> {
    NSUUID::initWithUUIDString(
        NSUUID::alloc(),
        &NSString::from_str(&store_id(root, session)),
    )
}
