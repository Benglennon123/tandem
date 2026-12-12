//! A pane made of several sections, each under its own header, such as General:
//! the default browser, search and links from other apps.

use std::rc::Rc;

use objc2_app_kit::NSView;

use super::form::Form;
use super::{Cx, Section};

/// Sections stacked in one pane.
pub(super) struct Stack {
    form: Form,
    parts: Vec<Rc<dyn Section>>,
}

impl Stack {
    /// Stacks `parts` in order, each under its header if it has one.
    pub(super) fn new(cx: &Rc<Cx>, parts: Vec<(Option<&str>, Rc<dyn Section>)>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        for (header, part) in &parts {
            if let Some(header) = header {
                form.caption(cx, header);
            }
            form.block(part.view());
        }
        let this = Rc::new(Self {
            form,
            parts: parts.into_iter().map(|(_, p)| p).collect(),
        });
        this.fit();
        this
    }
}

impl Section for Stack {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        for part in &self.parts {
            part.refresh();
        }
        self.fit();
    }

    fn fit(&self) {
        for part in &self.parts {
            part.fit();
        }
        self.form.layout();
    }
}
