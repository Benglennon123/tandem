//! Web panels for `--demo panel` and `--demo panel-float`: a chat, music and
//! notes, with the first open beside the page or over it.

use tandem_settings::{PanelMode, PanelSettings};
use tandem_ui_mac::mac::BrowserChrome;
use tandem_ui_mac::model::Command;

/// Gives `chrome` three panels and opens the first.
pub(crate) fn open(chrome: &BrowserChrome, floating: bool) {
    let mut panels = PanelSettings {
        enabled: true,
        ..PanelSettings::default()
    };
    if floating {
        panels.mode = PanelMode::Floating;
    }
    for (url, title) in [
        ("https://app.slack.com/client", "Slack"),
        ("https://open.spotify.com/", "Spotify"),
        ("https://www.notion.so/", "Notion"),
    ] {
        panels.add(url, title);
    }
    chrome.set_web_panels(panels);
    chrome.perform(Command::TogglePanel);
}
