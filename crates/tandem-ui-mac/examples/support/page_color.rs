//! `--page <rrggbb>`: a page of one color, seen through the active tab.

use objc2_app_kit::NSColor;
use tandem_ui_mac::mac::{BrowserChrome, PlaceholderBrowsers};
use tandem_ui_mac::tokens::Rgb;

/// Paints every page `color`, `0xRRGGBB`, and reports it for the active tab, as the
/// engine would.
pub(crate) fn show(chrome: &BrowserChrome, pages: &PlaceholderBrowsers, color: u32) {
    let (r, g, b) = Rgb::hex(color).unit();
    let fill = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0);
    for page in pages.borrow().iter() {
        page.setWantsLayer(true);
        if let Some(layer) = page.layer() {
            layer.setBackgroundColor(Some(&fill.CGColor()));
        }
    }
    if let Some(tab) = chrome.browser().and_then(|b| b.active_tab().map(|t| t.id)) {
        chrome.set_tab_page_color(tab, color);
    }
}
