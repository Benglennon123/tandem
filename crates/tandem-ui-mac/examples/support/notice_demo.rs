//! The protected media notice over the active page: `--demo notice` and
//! `notice-more`.

/// Draws the protected media notice, or its explanation, over the active page.
pub(crate) fn show(
    mtm: objc2::MainThreadMarker,
    window: &objc2_app_kit::NSWindow,
    browsers: &tandem_ui_mac::mac::PlaceholderBrowsers,
    more: bool,
) -> anyhow::Result<tandem_ui_mac::mac::TabPrompt> {
    use anyhow::Context as _;
    use tandem_ui_mac::mac::{PromptSpec, TabPrompt};
    use tandem_ui_mac::model::protected_media::{explanation, notice};

    if let Some(root) = window.contentView() {
        root.layoutSubtreeIfNeeded();
    }
    let over = browsers
        .borrow()
        .iter()
        .find(|v| v.window().is_some() && !v.isHiddenOrHasHiddenAncestor())
        .cloned()
        .context("no placeholder page on screen")?;
    let copy = if more {
        explanation()
    } else {
        notice("open.spotify.com")
    };
    let spec = PromptSpec {
        site: None,
        code: None,
        agent: None,
        title: copy.title,
        message: copy.message,
        fields: Vec::new(),
        rows: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: copy.decline.map(str::to_owned),
        also: None,
        modal: false,
        takes_focus: false,
    };
    Ok(TabPrompt::show(mtm, &over, &spec, Box::new(|_, _| {})))
}
