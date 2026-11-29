//! The `screenshot` tool, for when a snapshot is not enough. It is the one tool besides
//! `execute`, because a script gets an image only as base64 text, which the model cannot
//! see. See ADR 0031.

use base64::Engine as _;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use tandem_core::{Screenshot, ScreenshotOptions, TabId};

use crate::server::{TandemServer, to_mcp};

/// Arguments for `screenshot`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScreenshotArgs {
    /// Tab ID.
    pub tab: TabId,
    /// What to capture. The viewport by default.
    #[serde(flatten)]
    pub options: ScreenshotOptions,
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
        description = "See a tab as a small JPEG, for what a snapshot cannot read, such as \
                       a canvas or a chart. The viewport, `full_page`, or one element by \
                       `ref`. Its pixels are viewport CSS pixels unless it says otherwise, so \
                       `tandem.click(tab, { x, y })` takes them as they are. Prefer a \
                       snapshot: images cost more."
    )]
    async fn screenshot(
        &self,
        Parameters(args): Parameters<ScreenshotArgs>,
    ) -> Result<CallToolResult, McpError> {
        let shot = self
            .broker()
            .screenshot(self.agent(), args.tab, args.options)
            .await
            .map_err(to_mcp)?;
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
}
