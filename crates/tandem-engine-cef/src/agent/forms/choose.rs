//! Choosing in a custom control: a listbox or radio group among its own options, an
//! editable combobox by typing, and anything else, such as a menu button, by opening
//! it and choosing among what opened.
//!
//! A menu takes a path, one value per level. Each value but the last names a submenu,
//! which opens in turn, so `["Download", "CSV"]` walks File, Download, CSV in one
//! action.

use serde_json::json;
use tandem_core::NodeRef;
use tandem_core::action::{MouseButton, TypeMode};
use tandem_engine::EngineError;

use super::act::{enter_text, press_named, read_state, script};
use super::pick::{Choice, Picked, Showing, choices, opened, pick};
use crate::agent::AgentPage;
use crate::agent::pointer::reply;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// The roles of a popup's items.
const ITEM_ROLES: &[&str] = &["menuitem", "menuitemcheckbox", "menuitemradio", "option"];
/// The roles a popup built without ARIA is made of.
const PLAIN_ROLES: &[&str] = &["link", "button"];

/// The ref of node `backend` in the same frame as `like`.
fn ref_beside(like: &NodeRef, backend: i64) -> NodeRef {
    match like.as_str().split_once('e') {
        Some((frame, _)) if frame.starts_with('f') => NodeRef(format!("{frame}e{backend}")),
        _ => NodeRef(format!("e{backend}")),
    }
}

/// Every node with one of `roles` under `root`.
async fn query(devtools: &DevTools, root: i64, roles: &[&str]) -> Result<Vec<Choice>, EngineError> {
    let mut out = Vec::new();
    for role in roles {
        let params = json!({ "backendNodeId": root, "role": role });
        out.extend(choices(
            &devtools.call("Accessibility.queryAXTree", params).await?,
        ));
    }
    Ok(out)
}

async fn showing(devtools: &DevTools, root: i64) -> Result<Showing, EngineError> {
    Ok(Showing {
        items: query(devtools, root, ITEM_ROLES).await?,
        plain: query(devtools, root, PLAIN_ROLES).await?,
    })
}

fn one<'a>(located: &Located, values: &'a [String]) -> Result<&'a str, EngineError> {
    match values {
        [value] => Ok(value),
        _ => Err(script(format!(
            "a {} takes one option at a time",
            located.role
        ))),
    }
}

impl AgentPage {
    /// Picks `values` in a custom combobox, listbox, radio group or menu.
    pub(super) async fn choose_custom(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        values: &[String],
    ) -> Result<Option<String>, EngineError> {
        let option = match located.role.to_ascii_lowercase().as_str() {
            "radiogroup" => Some("radio"),
            "listbox" => Some("option"),
            _ => None,
        };
        if let Some(option) = option {
            let value = one(located, values)?;
            let found = query(devtools, located.backend, &[option]).await?;
            return match pick(&found, value) {
                Picked::One(backend) => self.press_choice(located, backend).await,
                Picked::Refused(why) => Err(script(why)),
            };
        }
        if read_state(devtools, located.backend).await?.editable {
            return self
                .type_and_pick(devtools, located, one(located, values)?)
                .await;
        }
        self.choose_path(devtools, located, values).await
    }

    /// Types `value` into an editable combobox, so its list shows matches, and picks
    /// the one that fits.
    async fn type_and_pick(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        value: &str,
    ) -> Result<Option<String>, EngineError> {
        let watch = self.watch().await?;
        enter_text(devtools, located.backend, TypeMode::Replace, value).await?;
        self.settled(watch).await?;
        let root = self.choice_root(devtools, located).await?;
        let found = query(devtools, root, &["option"]).await?;
        match pick(&found, value) {
            Picked::One(backend) => self.press_choice(located, backend).await,
            Picked::Refused(why) => Ok(Some(format!("typed {value:?}, but {why}"))),
        }
    }

    /// Opens `located` and chooses each value in turn, one menu level at a time.
    async fn choose_path(
        &mut self,
        devtools: &DevTools,
        located: &Located,
        path: &[String],
    ) -> Result<Option<String>, EngineError> {
        let root = self.choice_root(devtools, located).await?;
        let mut opener = (located.node_ref.clone(), located.backend);
        for (at, value) in path.iter().enumerate() {
            let found = self.open(devtools, root, &opener.0, opener.1).await?;
            let backend = match pick(&found, value) {
                Picked::One(backend) => backend,
                Picked::Refused(why) => {
                    press_named(devtools, "Escape").await?;
                    let level = if at == 0 {
                        String::new()
                    } else {
                        format!(" after {:?}", path[..at].join(" > "))
                    };
                    return Err(script(format!("{why}{level}")));
                }
            };
            if at + 1 == path.len() {
                return self.press_choice(located, backend).await;
            }
            opener = (ref_beside(&located.node_ref, backend), backend);
        }
        Ok(None)
    }

    /// Opens `opener` unless it is open already, and returns what opened. A popup that
    /// a click leaves shut gets the mouse over its opener, for menus that open on hover.
    async fn open(
        &mut self,
        devtools: &DevTools,
        root: i64,
        opener: &NodeRef,
        backend: i64,
    ) -> Result<Vec<Choice>, EngineError> {
        let before = showing(devtools, root).await?;
        if !read_state(devtools, backend).await?.expanded {
            self.press(opener, MouseButton::Left, 1, &[]).await?;
        }
        let after = showing(devtools, root).await?;
        if after != before {
            return Ok(opened(&before, after));
        }
        self.point_at(opener).await?;
        Ok(opened(&before, showing(devtools, root).await?))
    }

    /// Clicks the chosen node, beside `located` in its frame.
    async fn press_choice(
        &mut self,
        located: &Located,
        backend: i64,
    ) -> Result<Option<String>, EngineError> {
        let target = ref_beside(&located.node_ref, backend);
        self.press(&target, MouseButton::Left, 1, &[]).await?;
        Ok(None)
    }

    /// Where the choices for `located` are looked for: its document, or in a frame
    /// the node itself.
    async fn choice_root(
        &mut self,
        devtools: &DevTools,
        located: &Located,
    ) -> Result<i64, EngineError> {
        if located.node_ref.as_str().starts_with('f') {
            return Ok(located.backend);
        }
        let doc = devtools
            .call("DOM.getDocument", json!({ "depth": 0 }))
            .await?;
        reply::document_node(&doc).ok_or_else(|| script("the page has no document"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_refs_stay_in_their_frame() {
        assert_eq!(ref_beside(&NodeRef::from("e12"), 40).as_str(), "e40");
        assert_eq!(ref_beside(&NodeRef::from("f2e12"), 40).as_str(), "f2e40");
    }
}
