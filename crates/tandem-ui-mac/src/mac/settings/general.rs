//! The General pane: the default browser, the search engine, and where links
//! from other apps open, with their rules. The first two are sections the welcome shows too.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSPopUpButton, NSView};
use tandem_settings::OtherAppLinks;

use super::default_browser::DefaultBrowserSection;
use super::form::{Form, menu, select};
use super::link_rules::LinkRulesSection;
use super::search::SearchSection;
use super::stack::Stack;
use super::{Cx, Section};

/// Under the links menu.
const LINKS_HINT: &str = "A quick window closes when you are done. Move it to a space to keep it.";

/// The General pane, its parts stacked.
pub(super) fn general(cx: &Rc<Cx>) -> Rc<dyn Section> {
    Stack::new(
        cx,
        vec![
            (None, DefaultBrowserSection::new(cx) as Rc<dyn Section>),
            (Some("Search"), SearchSection::new(cx)),
            (Some("Links"), LinksSection::new(cx)),
            (None, LinkRulesSection::new(cx)),
        ],
    )
}

/// Where a link from another app opens when no rule covers it.
struct LinksSection {
    cx: Rc<Cx>,
    form: Form,
    links: Retained<NSPopUpButton>,
}

impl LinksSection {
    fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        let prefs = Rc::clone(&cx.prefs);
        let links = menu::<OtherAppLinks>(cx, move |v| {
            prefs.update(|s| s.links.from_other_apps = v);
        });
        let row = form.row(cx, "Links from other apps");
        row.set_hint(LINKS_HINT);
        row.control(&links);
        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            links,
        });
        this.refresh();
        this
    }
}

impl Section for LinksSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        select(&self.links, self.cx.prefs.get().links.from_other_apps);
        self.form.layout();
    }
}
