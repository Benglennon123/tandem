//! The FedCM sign-in chooser over the active page: `--demo sign-in`, one account in
//! the page's corner, and `sign-in-many`, two accounts and another, as a dialog.

/// Draws the sign-in chooser over the active page.
pub(crate) fn show(
    mtm: objc2::MainThreadMarker,
    window: &objc2_app_kit::NSWindow,
    browsers: &tandem_ui_mac::mac::PlaceholderBrowsers,
    many: bool,
) -> anyhow::Result<tandem_ui_mac::mac::TabPrompt> {
    use std::sync::Arc;

    use anyhow::Context as _;
    use tandem_ui_mac::mac::{ChooserSpec, PromptRow, TabPrompt};

    if let Some(root) = window.contentView() {
        root.layoutSubtreeIfNeeded();
    }
    let over = browsers
        .borrow()
        .iter()
        .find(|v| v.window().is_some() && !v.isHiddenOrHasHiddenAncestor())
        .cloned()
        .context("no placeholder page on screen")?;
    // A stand-in picture: tandem's own icon.
    let picture: Arc<[u8]> =
        Arc::from(&include_bytes!("../../../../site/public/apple-touch-icon.png")[..]);
    let ada = PromptRow {
        name: "Ada Lovelace".to_owned(),
        detail: "ada@example.com".to_owned(),
        picture: Some(picture.clone()),
        more: false,
    };
    let spec = if many {
        ChooserSpec {
            icon: Some(picture),
            title: "Sign in to stackoverflow.com".to_owned(),
            subtitle: "with google.com".to_owned(),
            rows: vec![
                ada,
                PromptRow {
                    name: "Bea Example".to_owned(),
                    detail: "bea@example.com".to_owned(),
                    picture: None,
                    more: false,
                },
                PromptRow {
                    name: "Use another account".to_owned(),
                    detail: String::new(),
                    picture: None,
                    more: true,
                },
            ],
            primary: None,
            note: String::new(),
            modal: true,
            takes_focus: false,
        }
    } else {
        ChooserSpec {
            icon: Some(picture),
            title: "Sign in to stackoverflow.com".to_owned(),
            subtitle: "with google.com".to_owned(),
            rows: vec![ada],
            primary: Some("Continue as Ada".to_owned()),
            note:
                "google.com will share your name, email address and profile picture with this site."
                    .to_owned(),
            modal: false,
            takes_focus: false,
        }
    };
    Ok(TabPrompt::show_chooser(
        mtm,
        &over,
        &spec,
        Box::new(|_, _| {}),
    ))
}
