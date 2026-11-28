//! The tabs the website's hero shows: you reading in your own tab while an agent
//! plans a trip in the tray. `--demo site` uses it, and `--icons <dir>` gives each
//! tab the favicon in `<dir>/<host>.png`, so tiles and rows show icons, not letters.

use std::path::Path;
use std::sync::Arc;

use tandem_ui_mac::model::{Browser, Section};

/// Builds the browser. Tabs whose icon file is missing keep their letter.
pub(crate) fn browser(icons: Option<&Path>) -> anyhow::Result<Browser> {
    let mut b = Browser::new("Personal");
    let personal = b.active_space().id();
    b.add_space("Work");
    b.add_space("Home");
    let mut ids = Vec::new();
    for (section, url, title) in [
        (Section::Essentials, "https://mail.example.com/", "Mail"),
        (
            Section::Essentials,
            "https://calendar.example.com/",
            "Calendar",
        ),
        (Section::Essentials, "https://music.example.com/", "Music"),
        (Section::Essentials, "https://photos.example.com/", "Photos"),
        (
            Section::Pinned,
            "https://reader.example.com/",
            "Reading list",
        ),
        (
            Section::Pinned,
            "https://kitchen.example.com/miso",
            "Miso soup, a recipe",
        ),
        (
            Section::Tabs,
            "https://fieldnotes.blog/kyoto",
            "Three slow days in Kyoto",
        ),
        (
            Section::Tabs,
            "https://weather.example.com/kyoto",
            "Kyoto, 10 day forecast",
        ),
        (
            Section::Tabs,
            "https://maps.example.com/higashiyama",
            "Higashiyama, walking route",
        ),
    ] {
        ids.push(b.add_tab(personal, section, url, title, false)?);
    }
    b.open_agent_tab(
        "claude",
        "https://stays.example.com/kyoto",
        "Ryokans, 12 to 15 May",
    );
    b.open_agent_tab(
        "claude",
        "https://rail.example.com/tokyo-kyoto",
        "Trains, Tokyo to Kyoto",
    );
    let confirm = b.open_agent_tab(
        "claude",
        "https://stays.example.com/checkout",
        "Pay the deposit",
    );
    b.set_control(
        confirm,
        tandem_core::Control::AwaitingHuman {
            reason: "confirm and pay".to_owned(),
        },
    )?;
    // The article is the tab you are on.
    b.activate(ids[6])?;

    if let Some(dir) = icons {
        let all: Vec<_> = b
            .tabs()
            .filter_map(|t| Some((t.id, host(&t.url)?)))
            .collect();
        for (id, host) in all {
            if let Ok(png) = std::fs::read(dir.join(format!("{host}.png"))) {
                b.set_favicon(id, Some(Arc::from(png)))?;
            }
        }
    }
    Ok(b)
}

/// The host of a URL, without a scheme, port or path.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', ':', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())
        .map(str::to_owned)
}
