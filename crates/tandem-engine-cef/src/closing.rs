//! Which browsers still have a view to draw over, as plain data with no CEF calls.
//!
//! CEF hands out a browser's view as a bare pointer and keeps handing it out after the
//! view is freed. Freeing the view is also what makes CEF finish closing, and on the way
//! it runs the page's `beforeunload` once more, so calls about a browser do arrive with
//! its view gone. [`Views`] holds a weak reference to each view from when the browser
//! arrived, and which browsers were told to close. See `embed::host_view`.

use std::collections::HashMap;

struct Entry<W> {
    view: W,
    closing: bool,
}

/// The view of each browser, held weakly as a `W`.
pub(crate) struct Views<W> {
    entries: HashMap<i32, Entry<W>>,
}

impl<W> Default for Views<W> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<W> Views<W> {
    /// A browser arrived, with this view.
    pub(crate) fn opened(&mut self, browser: i32, view: W) {
        let entry = Entry {
            view,
            closing: false,
        };
        self.entries.insert(browser, entry);
    }

    /// The browser was told to close, and nothing can stop it now.
    pub(crate) fn close(&mut self, browser: i32) {
        if let Some(entry) = self.entries.get_mut(&browser) {
            entry.closing = true;
        }
    }

    /// CEF reported the browser closed.
    pub(crate) fn closed(&mut self, browser: i32) {
        self.entries.remove(&browser);
    }

    /// The browser's view, if `load` still finds it alive.
    pub(crate) fn view<V>(&self, browser: i32, load: impl FnOnce(&W) -> Option<V>) -> Option<V> {
        self.entries.get(&browser).and_then(|e| load(&e.view))
    }

    /// The first live view that `is` accepts.
    pub(crate) fn find<V>(
        &self,
        load: impl Fn(&W) -> Option<V>,
        is: impl Fn(&V) -> bool,
    ) -> Option<V> {
        self.entries
            .values()
            .filter_map(|e| load(&e.view))
            .find(|view| is(view))
    }

    /// Whether the browser is on its way out: told to close, gone, or without a view.
    /// Nothing it asks can be shown or answered.
    pub(crate) fn is_closing<V>(&self, browser: i32, load: impl FnOnce(&W) -> Option<V>) -> bool {
        self.entries
            .get(&browser)
            .is_none_or(|e| e.closing || load(&e.view).is_none())
    }
}

#[cfg(test)]
mod tests {
    use std::rc::{Rc, Weak};

    use super::*;

    fn views(all: &[(i32, &Rc<str>)]) -> Views<Weak<str>> {
        let mut views = Views::default();
        for (id, view) in all {
            views.opened(*id, Rc::downgrade(view));
        }
        views
    }

    #[test]
    fn an_open_browser_has_its_view() {
        let page: Rc<str> = Rc::from("page");
        let views = views(&[(1, &page)]);
        assert_eq!(views.view(1, Weak::upgrade).as_deref(), Some("page"));
        assert!(!views.is_closing(1, Weak::upgrade));
    }

    #[test]
    fn a_freed_view_is_never_handed_out_and_means_closing() {
        let page: Rc<str> = Rc::from("page");
        let views = views(&[(1, &page)]);
        drop(page);
        assert_eq!(views.view(1, Weak::upgrade), None);
        assert!(views.is_closing(1, Weak::upgrade));
    }

    #[test]
    fn a_browser_told_to_close_is_closing_while_its_view_lives() {
        let (one, two): (Rc<str>, Rc<str>) = (Rc::from("one"), Rc::from("two"));
        let mut views = views(&[(1, &one), (2, &two)]);
        views.close(1);
        assert!(views.is_closing(1, Weak::upgrade));
        assert!(views.view(1, Weak::upgrade).is_some());
        assert!(!views.is_closing(2, Weak::upgrade));
    }

    #[test]
    fn a_closed_browser_is_forgotten() {
        let page: Rc<str> = Rc::from("page");
        let mut views = views(&[(1, &page)]);
        views.closed(1);
        assert_eq!(views.view(1, Weak::upgrade), None);
        assert!(views.is_closing(1, Weak::upgrade));
        // A close that comes after it leaves nothing behind.
        views.close(1);
        assert!(views.entries.is_empty());
    }

    #[test]
    fn find_skips_freed_views() {
        let (one, two): (Rc<str>, Rc<str>) = (Rc::from("same"), Rc::from("same"));
        let views = views(&[(1, &one), (2, &two)]);
        drop(one);
        let found = views.find(Weak::upgrade, |v| &**v == "same");
        assert!(found.is_some_and(|v| Rc::ptr_eq(&v, &two)));
        assert!(views.find(Weak::upgrade, |v| &**v == "other").is_none());
    }
}
