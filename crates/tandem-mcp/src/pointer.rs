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
    #[serde(default, rename = "ref")]
    pub target: Option<NodeRef>,
    /// Instead of `ref`: CSS pixels from the viewport's left, as in a screenshot.
    #[serde(default)]
    pub x: Option<f64>,
    /// With `x`: CSS pixels from the viewport's top.
    #[serde(default)]
    pub y: Option<f64>,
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
    /// `down`, `up`, `top`, `bottom`, `into_view` or `percent`.
    pub to: ScrollTo,
    /// Pages to move for `down` and `up`, 1 to 20. 1 by default.
    #[serde(default)]
    pub pages: Option<u32>,
    /// For `percent`: how far down to jump, 0 to 100.
    #[serde(default)]
    pub percent: Option<u8>,
}

impl ClickArgs {
    /// A click by `ref`, or at `x, y`. Exactly one of the two.
    pub(crate) fn action(self) -> Result<Action, String> {
        let count = self.count.unwrap_or(1);
        match (self.target, self.x, self.y) {
            (Some(target), None, None) => Ok(Action::Click {
                target,
                button: self.button,
                count,
                modifiers: self.modifiers,
            }),
            (None, Some(x), Some(y)) => Ok(Action::ClickAt {
                x: css_px(x, "x")?,
                y: css_px(y, "y")?,
                button: self.button,
                count,
                modifiers: self.modifiers,
            }),
            _ => Err("give either ref, or both x and y".to_owned()),
        }
    }
}

/// A position in whole CSS pixels.
fn css_px(value: f64, name: &str) -> Result<u32, String> {
    if value.is_finite() && value >= 0.0 && value < f64::from(u32::MAX) {
        Ok(value.round() as u32)
    } else {
        Err(format!("{name} must be a CSS pixel position, 0 or more"))
    }
}

impl ScrollArgs {
    fn action(self) -> Action {
        Action::Scroll {
            target: self.target,
            to: self.to,
            pages: self.pages,
            percent: self.percent,
        }
    }
}

#[tool_router(router = pointer_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "Click a node by its `ref` from a snapshot. Returns the page's url, \
                       title and what changed. Fails with `obscured` if something covers \
                       the node: close that first. For what has no ref, such as a canvas, \
                       give `x, y` in viewport CSS pixels instead, as read off a screenshot."
    )]
    async fn click(
        &self,
        Parameters(args): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tab = args.tab;
        let action = args
            .action()
            .map_err(|e| McpError::invalid_params(e, None))?;
        self.act(tab, action).await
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
                       bottom, or bring `ref` into view. `to` percent with `percent` jumps \
                       straight to that share of the way down, for long or virtual lists. \
                       `note` says where it ended, as a percentage."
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
            args.action().unwrap(),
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
            args.action().unwrap(),
            Action::Click { button: MouseButton::Right, count: 2, ref modifiers, .. }
                if modifiers == &[Modifier::Meta]
        ));
    }

    #[test]
    fn a_click_takes_a_ref_or_a_point() {
        let at = |v: serde_json::Value| serde_json::from_value::<ClickArgs>(v).unwrap().action();
        let tab = TabId::new();
        assert!(matches!(
            at(json!({ "tab": tab, "x": 10.4, "y": 20.6 })),
            Ok(Action::ClickAt { x: 10, y: 21, .. })
        ));
        let both = at(json!({ "tab": tab, "ref": "e3", "x": 1, "y": 1 }));
        assert_eq!(both.unwrap_err(), "give either ref, or both x and y");
        assert!(at(json!({ "tab": tab, "x": 1 })).is_err());
        assert!(at(json!({ "tab": tab, "x": -1, "y": 1 })).is_err());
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
                pages: None,
                percent: None,
            }
        );
        let bad =
            serde_json::from_value::<ScrollArgs>(json!({ "tab": TabId::new(), "to": "left" }));
        assert!(bad.is_err());
    }
}
