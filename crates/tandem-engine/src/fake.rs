//! A fake engine for tests, behind the `fake` feature.
//!
//! It loads nothing. Each page records its calls as text in a list the test can read,
//! and every snapshot is the same small sign-in form.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use tandem_core::{AxNode, AxTree, EngineKind, SessionId};
use url::Url;

use crate::{Attention, EngineBackend, EngineError, Page, PageOwner};

/// The calls every page of one [`FakeEngine`] received, in order.
pub type Calls = Arc<Mutex<Vec<String>>>;

/// A stand-in for the CEF engine.
#[derive(Debug, Default)]
pub struct FakeEngine {
    calls: Calls,
    prompt_on_open: Option<String>,
}

impl FakeEngine {
    /// A fake engine with an empty call list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pages report [`Attention::Needed`] with this reason as soon as they get an owner,
    /// as a page that opens a dialog at once does.
    #[must_use]
    pub fn prompt_on_open(mut self, reason: impl Into<String>) -> Self {
        self.prompt_on_open = Some(reason.into());
        self
    }

    /// The shared call list. Entries look like `open <session>`, `owner <agent>`,
    /// `navigate <url>`, `click 7` and `type 8 hi`.
    #[must_use]
    pub fn calls(&self) -> Calls {
        Arc::clone(&self.calls)
    }

    /// The tree every fake page returns: a heading, an email field and a button.
    #[must_use]
    pub fn tree() -> AxTree {
        let mut root = AxNode::new(0, "document");
        let mut heading = AxNode::new(1, "heading");
        heading.name = Some("Sign in".to_owned());
        let mut field = AxNode::new(2, "textbox");
        field.name = Some("Email".to_owned());
        let mut button = AxNode::new(3, "button");
        button.name = Some("Continue".to_owned());
        root.children = vec![heading, field, button];
        AxTree { root }
    }
}

fn push(calls: &Calls, call: String) {
    calls
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(call);
}

#[async_trait]
impl EngineBackend for FakeEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Cef
    }

    async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError> {
        push(&self.calls, format!("open {session}"));
        Ok(Box::new(FakePage {
            calls: Arc::clone(&self.calls),
            prompt_on_open: self.prompt_on_open.clone(),
            url: None,
        }))
    }
}

struct FakePage {
    calls: Calls,
    prompt_on_open: Option<String>,
    url: Option<Url>,
}

#[async_trait]
impl Page for FakePage {
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
        push(&self.calls, format!("navigate {url}"));
        self.url = Some(url.clone());
        Ok(())
    }

    fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
        Ok(FakeEngine::tree())
    }

    async fn click(&mut self, node_ref: u64) -> Result<(), EngineError> {
        push(&self.calls, format!("click {node_ref}"));
        Ok(())
    }

    async fn type_text(&mut self, node_ref: u64, text: &str) -> Result<(), EngineError> {
        push(&self.calls, format!("type {node_ref} {text}"));
        Ok(())
    }

    fn set_owner(&mut self, owner: PageOwner) {
        push(&self.calls, format!("owner {}", owner.agent));
        if let Some(reason) = &self.prompt_on_open {
            (owner.attention)(Attention::Needed {
                reason: reason.clone(),
            });
        }
    }
}
