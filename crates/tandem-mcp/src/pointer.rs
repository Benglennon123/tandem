//! Pointer tools: click, hover, drag and scroll.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use tandem_core::action::{Modifier, MouseButton, ScrollTo};
use tandem_core::{Action, NodeRef, TabId};

use crate::TandemServer;

/// Arguments for `click`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ClickArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The node, from a snapshot.
    #[serde(rename = "ref")]
    pub target: NodeRef,
    /// `left` (the default), `middle` or `right`.
    #[serde(default)]
    pub button: MouseButton,
    /// 2 for a double click, 3 for a triple click. 1 by default.
    #[serde(default)]
    pub count: Option<u8>,
    /// Keys to hold: `alt`, `control`, `meta`, `shift`.
    #[serde(default)]
    pub modifiers: Vec<Modifier>,
}

/// Arguments for `hover`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct HoverArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The node, from a snapshot.
    #[serde(rename = "ref")]
    pub target: NodeRef,
}

/// Arguments for `drag`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DragArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The node to drag, from a snapshot.
    pub from: NodeRef,
    /// The node to drop it on, from a snapshot.
    pub to: NodeRef,
}

/// Arguments for `scroll`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScrollArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The node to scroll, or to bring into view. The page by default.
    #[serde(default, rename = "ref")]
    pub target: Option<NodeRef>,
    /// `down`, `up`, `top`, `bottom` or `into_view`.
    pub to: ScrollTo,
    /// Pages to move for `down` and `up`, 1 to 20. 1 by default.
    #[serde(default)]
    pub pages: Option<u32>,
}

impl ClickArgs {
    fn action(self) -> Action {
        Action::Click {
            target: self.target,
            button: self.button,
            count: self.count.unwrap_or(1),
            modifiers: self.modifiers,
        }
    }
}

impl ScrollArgs {
    fn action(self) -> Action {
        Action::Scroll {
            target: self.target,
            to: self.to,
            pages: self.pages,
        }
    }
}

#[tool_router(router = pointer_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "Click a node by its `ref` from a snapshot. Returns the page's url, \
                       title and what changed. Fails with `obscured` if something covers \
                       the node: close that first."
    )]
    async fn click(
        &self,
        Parameters(args): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tab = args.tab;
        self.act(tab, args.action()).await
    }

    #[tool(description = "Move the pointer over a node, to open hover menus and tooltips.")]
    async fn hover(
        &self,
        Parameters(args): Parameters<HoverArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Hover {
            target: args.target,
        };
        self.act(args.tab, action).await
    }

    #[tool(description = "Drag the node `from` and drop it on the node `to`.")]
    async fn drag(
        &self,
        Parameters(args): Parameters<DragArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Drag {
            from: args.from,
            to: args.to,
        };
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Scroll the page, or the box holding `ref`, `to` down, up, top or \
                       bottom, or bring `ref` into view. `note` says where it ended, as a \
                       percentage."
    )]
    async fn scroll(
        &self,
        Parameters(args): Parameters<ScrollArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tab = args.tab;
        self.act(tab, args.action()).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn click_defaults_to_one_left_click() {
        let args: ClickArgs =
            serde_json::from_value(json!({ "tab": TabId::new(), "ref": "e3" })).unwrap();
        assert_eq!(
            args.action(),
            Action::Click {
                target: NodeRef::from("e3"),
                button: MouseButton::Left,
                count: 1,
                modifiers: Vec::new(),
            }
        );
        let args: ClickArgs = serde_json::from_value(json!({
            "tab": TabId::new(), "ref": "e3", "button": "right", "count": 2,
            "modifiers": ["meta"],
        }))
        .unwrap();
        assert!(matches!(
            args.action(),
            Action::Click { button: MouseButton::Right, count: 2, ref modifiers, .. }
                if modifiers == &[Modifier::Meta]
        ));
    }

    #[test]
    fn scroll_takes_a_place_and_an_optional_ref() {
        let args: ScrollArgs =
            serde_json::from_value(json!({ "tab": TabId::new(), "to": "bottom" })).unwrap();
        assert_eq!(
            args.action(),
            Action::Scroll {
                target: None,
                to: ScrollTo::Bottom,
                pages: None
            }
        );
        let bad =
            serde_json::from_value::<ScrollArgs>(json!({ "tab": TabId::new(), "to": "left" }));
        assert!(bad.is_err());
    }
}
