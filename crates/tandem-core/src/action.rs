//! What an agent asks a tab to do, what it gets back, and the record the broker keeps.
//!
//! [`Action`] is the one way to act on a page. A new kind of input is a new variant,
//! never a new engine method. Every action returns the same [`ActionResult`]. See
//! ADR 0027.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::dialog::OpenDialog;
use crate::ids::{ActionId, AgentId, TabId};
use crate::snapshot::{NodeRef, Snapshot};

/// The longest an agent may wait in one [`Action::Wait`].
pub const WAIT_MAX_MS: u32 = 10_000;

/// Something an agent asked a tab to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// Click a node.
    Click {
        /// The node, from a snapshot.
        #[serde(rename = "ref")]
        target: NodeRef,
        /// Which button. Left by default.
        #[serde(default)]
        button: MouseButton,
        /// How many clicks, 2 for a double click. 1 by default.
        #[serde(default = "one")]
        count: u8,
        /// Keys held during the click.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Click a point in the viewport, for canvas and other things outside the tree.
    ClickAt {
        /// CSS pixels from the viewport's left edge.
        #[serde(deserialize_with = "whole::u32")]
        x: u32,
        /// CSS pixels from the viewport's top edge.
        #[serde(deserialize_with = "whole::u32")]
        y: u32,
        /// Which button. Left by default.
        #[serde(default)]
        button: MouseButton,
        /// How many clicks, 2 for a double click. 1 by default.
        #[serde(default = "one")]
        count: u8,
        /// Keys held during the click.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Answer the JavaScript dialog open in the tab.
    HandleDialog {
        /// OK, or leave the page, when true. Cancel, or stay, when false.
        accept: bool,
        /// The text to enter in a prompt. Only for a prompt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Type text into a field.
    Type {
        /// The field, from a snapshot.
        #[serde(rename = "ref")]
        target: NodeRef,
        /// The text to enter.
        text: String,
        /// Replace what the field holds, or add to it. Replace by default.
        #[serde(default)]
        mode: TypeMode,
        /// Press Enter afterwards.
        #[serde(default)]
        submit: bool,
    },
    /// Set several fields at once. What a value means depends on the field's role.
    Fill {
        /// The fields and their values.
        fields: Vec<FieldValue>,
    },
    /// Choose options in a select or listbox.
    Select {
        /// The select, from a snapshot.
        #[serde(rename = "ref")]
        target: NodeRef,
        /// The options to choose, by value or label.
        values: Vec<String>,
    },
    /// Move the pointer over a node.
    Hover {
        /// The node, from a snapshot.
        #[serde(rename = "ref")]
        target: NodeRef,
    },
    /// Drag one node onto another, as real HTML5 drag and drop.
    Drag {
        /// The node to drag.
        from: NodeRef,
        /// The node to drop it on.
        to: NodeRef,
    },
    /// Press a key, such as `Enter`, `Escape` or `Control+a`.
    PressKey {
        /// The key, with any modifiers joined by `+`.
        key: String,
        /// The node to focus first. The focused node by default.
        #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
        target: Option<NodeRef>,
    },
    /// Scroll the page or a node.
    Scroll {
        /// The node to scroll, or to scroll into view. The page by default.
        #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
        target: Option<NodeRef>,
        /// Where to scroll.
        to: ScrollTo,
        /// How many pages, for `down` and `up`. 1 by default.
        #[serde(
            default,
            deserialize_with = "whole::opt_u32",
            skip_serializing_if = "Option::is_none"
        )]
        pages: Option<u32>,
        /// How far down to go, from 0 to 100, for `percent`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(with = "Option<f64>")]
        percent: Option<Percent>,
    },
    /// Set the files of a file input.
    Upload {
        /// The file input, from a snapshot.
        #[serde(rename = "ref")]
        target: NodeRef,
        /// Files to choose. Only allowed folders may be read.
        paths: Vec<PathBuf>,
    },
    /// Load a URL.
    Navigate {
        /// The URL.
        url: Url,
    },
    /// Go back in history.
    Back,
    /// Go forward in history.
    Forward,
    /// Load the page again.
    Reload,
    /// Wait until text shows, text goes, or a node goes. See [`crate::wait::WaitFor`].
    Wait {
        /// Text to wait for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Text to wait to go away.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gone: Option<String>,
        /// A node to wait to go, or to look inside for `text` and `gone`.
        #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
        target: Option<NodeRef>,
        /// How long to wait, at most [`WAIT_MAX_MS`].
        timeout_ms: u32,
    },
}

fn one() -> u8 {
    1
}

impl Action {
    /// A short fixed name for logs and errors, such as `click`. Never holds arguments.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Click { .. } => "click",
            Self::ClickAt { .. } => "click_at",
            Self::HandleDialog { .. } => "handle_dialog",
            Self::Type { .. } => "type",
            Self::Fill { .. } => "fill",
            Self::Select { .. } => "select",
            Self::Hover { .. } => "hover",
            Self::Drag { .. } => "drag",
            Self::PressKey { .. } => "press_key",
            Self::Scroll { .. } => "scroll",
            Self::Upload { .. } => "upload",
            Self::Navigate { .. } => "navigate",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::Wait { .. } => "wait",
        }
    }
}

/// A mouse button.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    /// The main button.
    #[default]
    Left,
    /// The wheel button.
    Middle,
    /// The context menu button.
    Right,
}

/// A key held during a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    /// Option.
    Alt,
    /// Control.
    Control,
    /// Command.
    Meta,
    /// Shift.
    Shift,
}

/// How typing treats what a field already holds.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TypeMode {
    /// Clear the field first.
    #[default]
    Replace,
    /// Add to the end.
    Append,
}

/// Where a scroll goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScrollTo {
    /// Down by pages.
    Down,
    /// Up by pages.
    Up,
    /// To the top.
    Top,
    /// To the bottom.
    Bottom,
    /// Until the node is on screen.
    IntoView,
    /// Straight to `percent` of the way down, in one jump. For long and virtual lists.
    Percent,
}

/// One field and its value, for [`Action::Fill`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FieldValue {
    /// The field, from a snapshot.
    #[serde(rename = "ref")]
    pub target: NodeRef,
    /// Text for a text field, `true` or `false` for a checkbox, an option for a select,
    /// a number for a slider. JSON booleans and numbers are read as text.
    #[serde(deserialize_with = "crate::form::scalar_text")]
    pub value: String,
}

/// A download an action started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Download {
    /// ID to pass to `read_download`.
    pub id: String,
    /// The file's name.
    pub name: String,
}

/// What every action returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ActionResult {
    /// The page's URL afterwards.
    pub url: Option<Url>,
    /// The page's title afterwards.
    pub title: String,
    /// Tabs the action opened, such as popups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_tabs: Vec<TabId>,
    /// Downloads the action started.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downloads: Vec<Download>,
    /// What changed on the page since the agent's last snapshot of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Snapshot>,
    /// Something the agent should know, such as a ref that moved to a new node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A JavaScript dialog left open, waiting for `handle_dialog`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<OpenDialog>,
    /// Rules for the site the tab reached, the first time this agent
    /// reaches it. See ADR 0051.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_rules: Option<String>,
}

impl ActionResult {
    /// A result with only the page's URL and title.
    #[must_use]
    pub fn at(url: Option<Url>, title: impl Into<String>) -> Self {
        Self {
            url,
            title: title.into(),
            new_tabs: Vec::new(),
            downloads: Vec::new(),
            snapshot: None,
            note: None,
            dialog: None,
            site_rules: None,
        }
    }
}

/// One thing the broker accepted from an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum LogEntry {
    /// An action on the page.
    Act(Action),
    /// A snapshot of the page.
    Snapshot,
    /// The agent asked the human to step in.
    RequestHuman {
        /// Why, as shown to the human.
        reason: String,
    },
    /// The agent took control back after asking for the human.
    HandBack,
    /// The agent closed the tab.
    CloseTab,
    /// The agent took one of the human's tabs.
    TakeTab,
    /// The agent gave a tab it took back to the human.
    ReleaseTab,
    /// A screenshot of the page.
    Screenshot,
    /// Page JavaScript the agent ran. See [`crate::evaluate`].
    Evaluate,
    /// The tab's console messages and requests. See [`crate::devlog`].
    DevLog,
    /// A tailor the agent tried on its tab, or handed to the human. See ADR 0052.
    Tailor,
}

/// One line in an agent's action log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRecord {
    /// Unique ID of this entry.
    pub id: ActionId,
    /// Agent that took the action.
    pub agent: AgentId,
    /// Tab the action targeted.
    pub tab: TabId,
    /// What the agent did.
    pub entry: LogEntry,
    /// When the broker accepted it.
    pub at: SystemTime,
}

/// How far down a box is, from 0 to 100, fraction and all. A long list needs the
/// fraction: on 5,000 rows, 1 percent is 50 of them.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Percent(f64);

// Never NaN, so equality is total.
impl Eq for Percent {}

impl Percent {
    /// `value` held between 0 and 100, or `None` if it is not a number.
    #[must_use]
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then(|| Self(value.clamp(0.0, 100.0)))
    }

    /// The value, from 0 to 100.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for Percent {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = f64::deserialize(d)?;
        Self::new(n).ok_or_else(|| serde::de::Error::custom("expected a number from 0 to 100"))
    }
}

/// Whole numbers an agent may write with a fraction, such as `pages: 2.5`. Models
/// compute these, so a fraction is rounded rather than refused.
mod whole {
    use serde::{Deserialize, Deserializer, de::Error};

    /// A `u32`, rounded.
    pub(super) fn u32<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let n = f64::deserialize(d)?;
        if n.is_finite() && n >= 0.0 {
            // Held in range first, so the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let whole = n.round().min(f64::from(u32::MAX)) as u32;
            Ok(whole)
        } else {
            Err(D::Error::custom(format!(
                "expected a number from 0, got {n}"
            )))
        }
    }

    /// An optional `u32`, rounded.
    pub(super) fn opt_u32<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
        u32(d).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percents_keep_their_fraction_and_whole_numbers_are_rounded() {
        let scroll: Action =
            serde_json::from_str(r#"{"kind":"scroll","to":"percent","percent":74.41}"#).unwrap();
        assert!(
            matches!(scroll, Action::Scroll { percent: Some(p), .. } if p.get() == 74.41),
            "{scroll:?}"
        );
        let scroll: Action =
            serde_json::from_str(r#"{"kind":"scroll","to":"down","pages":36.18}"#).unwrap();
        assert!(
            matches!(
                scroll,
                Action::Scroll {
                    pages: Some(36),
                    ..
                }
            ),
            "{scroll:?}"
        );
        let over: Action =
            serde_json::from_str(r#"{"kind":"scroll","to":"percent","percent":140}"#).unwrap();
        assert!(matches!(over, Action::Scroll { percent: Some(p), .. } if p.get() == 100.0));
        assert_eq!(Percent::new(f64::NAN), None);
        let at: Action = serde_json::from_str(r#"{"kind":"click_at","x":10.4,"y":20.6}"#).unwrap();
        assert!(matches!(at, Action::ClickAt { x: 10, y: 21, .. }), "{at:?}");
        let bad = serde_json::from_str::<Action>(r#"{"kind":"click_at","x":-3,"y":1}"#);
        assert!(bad.is_err());
    }

    #[test]
    fn actions_read_like_the_tools() {
        let click: Action = serde_json::from_str(r#"{"kind":"click","ref":"e12"}"#).unwrap();
        assert_eq!(
            click,
            Action::Click {
                target: NodeRef::from("e12"),
                button: MouseButton::Left,
                count: 1,
                modifiers: Vec::new(),
            }
        );
        let wait = Action::Wait {
            text: Some("Done".into()),
            gone: None,
            target: None,
            timeout_ms: 500,
        };
        let json = serde_json::to_string(&wait).unwrap();
        assert_eq!(json, r#"{"kind":"wait","text":"Done","timeout_ms":500}"#);
        assert_eq!(Action::Back.name(), "back");
        let at: Action = serde_json::from_str(r#"{"kind":"click_at","x":10,"y":20}"#).unwrap();
        assert!(
            matches!(
                at,
                Action::ClickAt {
                    x: 10,
                    y: 20,
                    count: 1,
                    ..
                }
            ),
            "{at:?}"
        );
        let answer: Action =
            serde_json::from_str(r#"{"kind":"handle_dialog","accept":false}"#).unwrap();
        assert_eq!(
            answer,
            Action::HandleDialog {
                accept: false,
                text: None
            }
        );
    }

    #[test]
    fn a_bare_result_leaves_out_empty_parts() {
        let result = ActionResult::at(None, "Home");
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json, serde_json::json!({"url": null, "title": "Home"}));
    }
}
