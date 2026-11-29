//! Keyboard and form tools: type_text, press_key, fill_form, select_option and
//! upload_file.

use std::path::PathBuf;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use tandem_core::action::{FieldValue, TypeMode};
use tandem_core::{Action, NodeRef, TabId};

use crate::TandemServer;

/// Arguments for `type_text`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TypeTextArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The field, from a snapshot: a textbox, textarea or editable area.
    #[serde(rename = "ref")]
    pub target: NodeRef,
    /// Text to enter.
    pub text: String,
    /// `replace` what the field holds, or `append`. Replace by default.
    #[serde(default)]
    pub mode: TypeMode,
    /// Press Enter afterwards, as to send a search.
    #[serde(default)]
    pub submit: bool,
}

/// Arguments for `press_key`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PressKeyArgs {
    /// Tab ID.
    pub tab: TabId,
    /// A key or chord, such as `Enter`, `Escape`, `ArrowDown`, `Tab` or `Control+a`.
    pub key: String,
    /// The node to focus first. The focused node by default.
    #[serde(default, rename = "ref")]
    pub target: Option<NodeRef>,
}

/// Arguments for `fill_form`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FillFormArgs {
    /// Tab ID.
    pub tab: TabId,
    /// Each field's `ref` and `value`.
    pub fields: Vec<FieldValue>,
}

/// Arguments for `select_option`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SelectOptionArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The select, combobox, listbox or radio group, from a snapshot.
    #[serde(rename = "ref")]
    pub target: NodeRef,
    /// The options to choose, by value or label. More than one only for a multiple select.
    pub values: Vec<String>,
}

/// Arguments for `upload_file`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UploadFileArgs {
    /// Tab ID.
    pub tab: TabId,
    /// The file input, from a snapshot.
    #[serde(rename = "ref")]
    pub target: NodeRef,
    /// Absolute paths of the files, inside the allowed upload folders.
    pub paths: Vec<PathBuf>,
}

#[tool_router(router = forms_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "Type text into a field by its `ref`: a textbox, textarea or editable \
                       area. Replaces what it holds unless `mode` is `append`. `submit` \
                       presses Enter afterwards."
    )]
    async fn type_text(
        &self,
        Parameters(args): Parameters<TypeTextArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Type {
            target: args.target,
            text: args.text,
            mode: args.mode,
            submit: args.submit,
        };
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Press a key or chord, such as `Enter`, `Escape`, `ArrowDown`, `Tab` \
                       or `Control+a`, on the focused node or on `ref`."
    )]
    async fn press_key(
        &self,
        Parameters(args): Parameters<PressKeyArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::PressKey {
            key: args.key,
            target: args.target,
        };
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Fill many fields in one call: `fields` is `[{ref, value}]`. Text for \
                       textboxes and dates, `true` or `false` for checkboxes and switches, \
                       `true` to pick a radio, the option for selects, comboboxes and radio \
                       groups, a number for sliders."
    )]
    async fn fill_form(
        &self,
        Parameters(args): Parameters<FillFormArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Fill {
            fields: args.fields,
        };
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Choose options in a select, combobox, listbox or radio group by `ref`, \
                       by value or label. Fails with the list of options if one is missing."
    )]
    async fn select_option(
        &self,
        Parameters(args): Parameters<SelectOptionArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Select {
            target: args.target,
            values: args.values,
        };
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Choose files for a file input by `ref`. `paths` are absolute, and must \
                       be in an allowed folder, such as where your downloads go."
    )]
    async fn upload_file(
        &self,
        Parameters(args): Parameters<UploadFileArgs>,
    ) -> Result<CallToolResult, McpError> {
        let action = Action::Upload {
            target: args.target,
            paths: args.paths,
        };
        self.act(args.tab, action).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn fill_form_reads_booleans_and_numbers_as_values() {
        let args: FillFormArgs = serde_json::from_value(json!({
            "tab": TabId::new(),
            "fields": [
                { "ref": "e1", "value": "Ada" },
                { "ref": "e2", "value": true },
                { "ref": "e3", "value": 21.5 },
            ],
        }))
        .unwrap();
        let values: Vec<&str> = args.fields.iter().map(|f| f.value.as_str()).collect();
        assert_eq!(values, ["Ada", "true", "21.5"]);
    }

    #[test]
    fn type_text_replaces_by_default() {
        let args: TypeTextArgs =
            serde_json::from_value(json!({ "tab": TabId::new(), "ref": "e3", "text": "hi" }))
                .unwrap();
        assert_eq!(args.mode, TypeMode::Replace);
        assert!(!args.submit);
    }
}
