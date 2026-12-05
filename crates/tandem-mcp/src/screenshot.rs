//! The `screenshot` tool, for when a snapshot is not enough. It is the one tool besides
//! `execute`, because a script gets an image only as base64 text, which the model cannot
//! see. See ADR 0031.

use base64::Engine as _;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use tandem_broker::BrokerError;
use tandem_core::{Screenshot, ScreenshotOptions, TabId};

use crate::server::{TandemServer, to_mcp};

/// What an agent can do about a tab ID that names no tab.
const LEAVE_IT_OUT: &str = "Leave `tab` out to see your current tab";

/// Arguments for `screenshot`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScreenshotArgs {
    /// Tab ID. Leave it out for your current tab.
    #[serde(default)]
    pub tab: Option<String>,
    /// What to capture. The viewport by default.
    #[serde(flatten)]
    pub options: ScreenshotOptions,
}

/// The tab the agent named, if any. A string that is no tab ID gets the same error as
/// an ID of no tab, saying how to leave it out.
fn given_tab(tab: Option<&str>) -> Result<Option<TabId>, McpError> {
    let Some(tab) = tab.filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    serde_json::from_value(serde_json::Value::from(tab))
        .map(Some)
        .map_err(|_| {
            McpError::invalid_params(
                format!("unknown tab {tab:?}. {LEAVE_IT_OUT}"),
                Some(serde_json::json!({ "kind": "unknown_tab" })),
            )
        })
}

/// The broker's error, with how to leave the tab out when it named no tab.
fn screenshot_error(e: BrokerError) -> McpError {
    let unknown = matches!(e, BrokerError::UnknownTab(_));
    let mut err = to_mcp(e);
    if unknown {
        err.message = format!("{}. {LEAVE_IT_OUT}", err.message).into();
    }
    err
}

/// The image, then one line on how to click what it shows.
pub(crate) fn image_result(shot: &Screenshot) -> CallToolResult {
    let data = base64::engine::general_purpose::STANDARD.encode(&shot.bytes);
    let mut note = format!("{}x{} image. {}", shot.width, shot.height, shot.map.hint());
    if let Some(cut) = &shot.cut {
        note.push_str(&format!(". {cut}"));
    }
    CallToolResult::success(vec![
        ContentBlock::image(data, shot.mime.clone()),
        ContentBlock::text(note),
    ])
}

#[tool_router(router = screenshot_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "See your current tab, or `tab`, as a small JPEG, for what a \
                       snapshot cannot read, such as a canvas. The viewport, `full_page`, or \
                       one element by `ref`. Images cost more than a snapshot."
    )]
    async fn screenshot(
        &self,
        Parameters(args): Parameters<ScreenshotArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tab = given_tab(args.tab.as_deref())?;
        let shot = self
            .broker()
            .screenshot(self.agent(), tab, args.options)
            .await
            .map_err(screenshot_error)?;
        Ok(image_result(&shot))
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::PointMap;

    use super::*;

    #[test]
    fn an_image_comes_with_how_to_click_it() {
        let shot = Screenshot {
            mime: "image/jpeg".to_owned(),
            bytes: vec![0xff, 0xd8],
            width: 640,
            height: 400,
            map: PointMap {
                left: 0.0,
                top: 0.0,
                css_per_px: 1.0,
            },
            cut: Some("cut at 3200 of 9000 CSS px".to_owned()),
        };
        let result = image_result(&shot);
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["content"][0]["type"], "image");
        assert_eq!(json["content"][0]["data"], "/9g=");
        let note = json["content"][1]["text"].as_str().unwrap();
        assert!(note.starts_with("640x400 image. image pixels are viewport CSS pixels"));
        assert!(note.ends_with("cut at 3200 of 9000 CSS px"));
    }

    #[test]
    fn a_made_up_tab_says_how_to_leave_it_out() {
        assert_eq!(given_tab(None).unwrap(), None);
        assert_eq!(given_tab(Some("")).unwrap(), None);
        let tab = TabId::new();
        assert_eq!(given_tab(Some(&tab.to_string())).unwrap(), Some(tab));
        for made_up in ["0", "x"] {
            let err = given_tab(Some(made_up)).unwrap_err();
            assert!(err.message.contains(LEAVE_IT_OUT), "{}", err.message);
        }
        let err = screenshot_error(BrokerError::UnknownTab(tab));
        assert!(err.message.ends_with(LEAVE_IT_OUT), "{}", err.message);
        let err = screenshot_error(BrokerError::NoTab);
        assert!(!err.message.contains(LEAVE_IT_OUT), "{}", err.message);
    }
}
