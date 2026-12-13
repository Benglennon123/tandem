//! The passwords page and the save card with made-up logins: `--demo passwords`,
//! `passwords-open`, `passwords-deleted`, `passwords-never`, `passwords-empty`,
//! `passwords-no-key` and `save-password`.

// Presses the page's own buttons, as a click would. AppKit marks that unsafe.
#![allow(unsafe_code)]

use std::sync::Arc;

use anyhow::Context as _;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSButton, NSSegmentedControl, NSView, NSWindow};
use tandem_ui_mac::mac::{
    BrowserChrome, LoginBook, PlaceholderBrowsers, PromptSite, PromptSpec, SettingsUi, TabPrompt,
    set_logins,
};
use tandem_ui_mac::model::passwords::{Listed, Login, NeverSite};
use tandem_ui_mac::model::settings_page::SettingsPane;

/// A store of made-up logins that takes every change.
struct MadeUp(Listed);

impl LoginBook for MadeUp {
    fn list(&self) -> Listed {
        self.0.clone()
    }
    fn reveal(&self, _id: i32) -> Option<zeroize::Zeroizing<String>> {
        None
    }
    fn remove(&self, _id: i32) -> bool {
        true
    }
    fn restore(&self, _id: i32) -> bool {
        true
    }
    fn unblock(&self, _realm: &str) -> bool {
        true
    }
}

fn listed(which: &str) -> Listed {
    let logins = [
        ("https://alderbank.example", "j.marsh"),
        ("https://fernpost.example", "june@mail.example"),
        ("https://fernpost.example", "studio@mail.example"),
        ("https://harbour.example", "june@mail.example"),
        ("https://www.kitewire.example", "junemarsh"),
        ("https://oatandrye.example", "june@mail.example"),
        ("https://tidebook.example", ""),
    ];
    let never = ["https://clinic.example", "https://payroll.example"];
    match which {
        "passwords-empty" => Listed::Ready(Vec::new(), Vec::new()),
        "passwords-no-key" => Listed::NoKey,
        _ => Listed::Ready(
            logins
                .iter()
                .zip(1..)
                .map(|((origin, username), id)| Login {
                    id,
                    origin: (*origin).to_owned(),
                    username: (*username).to_owned(),
                })
                .collect(),
            never
                .iter()
                .map(|origin| NeverSite {
                    realm: format!("{origin}/"),
                    origin: (*origin).to_owned(),
                })
                .collect(),
        ),
    }
}

/// Finds a view under `root`.
fn find<T>(root: &NSView, test: &dyn Fn(&NSView) -> Option<T>) -> Option<T> {
    test(root).or_else(|| root.subviews().iter().find_map(|v| find(&v, test)))
}

/// Presses the button with this title or VoiceOver label.
fn press(window: &NSWindow, name: &str) -> anyhow::Result<()> {
    let root = window.contentView().context("no content view")?;
    find(&root, &|v| {
        let button = v.downcast_ref::<NSButton>()?;
        // SAFETY: an NSAccessibility getter every view has.
        let label: Option<objc2::rc::Retained<objc2_foundation::NSString>> =
            unsafe { objc2::msg_send![button, accessibilityLabel] };
        let label = label.map(|l| l.to_string());
        (button.title().to_string() == name || label.as_deref() == Some(name)).then(|| {
            // SAFETY: a click with no sender, on the main thread.
            unsafe { button.performClick(None) };
        })
    })
    .with_context(|| format!("no button {name}"))?;
    super::settle::settle(std::time::Duration::from_millis(400));
    Ok(())
}

/// Settings on the passwords page, on a settings file of its own.
pub(super) fn show(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
    which: &str,
) -> anyhow::Result<SettingsUi> {
    let dir = std::env::temp_dir().join("tandem-passwords-demo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the demo profile")?;
    let list = listed(which);
    set_logins(Arc::new(move || Some(Arc::new(MadeUp(list.clone())))));
    let store = tandem_settings::SettingsStore::open(&dir);
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, |_| {});
    ui.show_pane(chrome.cover_host(), SettingsPane::Passwords);
    super::settle::settle(std::time::Duration::from_millis(400));
    let window = chrome.window().context("the chrome has no window")?;
    match which {
        "passwords-open" | "passwords-deleted" => {
            press(&window, "harbour.example, june@mail.example")?;
            if which == "passwords-deleted" {
                press(&window, "Delete")?;
            }
        }
        "passwords-never" => {
            let root = window.contentView().context("no content view")?;
            find(&root, &|v| {
                let halves = v.downcast_ref::<NSSegmentedControl>()?;
                halves.setSelectedSegment(1);
                // SAFETY: sends the control's own action to its own target.
                unsafe { halves.sendAction_to(halves.action(), halves.target().as_deref()) };
                Some(())
            })
            .context("no halves")?;
        }
        _ => {}
    }
    Ok(ui)
}

/// The save card over the active page.
pub(super) fn save_card(
    mtm: MainThreadMarker,
    window: &NSWindow,
    browsers: &PlaceholderBrowsers,
) -> anyhow::Result<TabPrompt> {
    if let Some(root) = window.contentView() {
        root.layoutSubtreeIfNeeded();
    }
    let over = browsers
        .borrow()
        .iter()
        .find(|v| v.window().is_some() && !v.isHiddenOrHasHiddenAncestor())
        .cloned()
        .context("no placeholder page on screen")?;
    let copy = tandem_ui_mac::model::password_save::copy(
        "https://harbour.example",
        "june@mail.example",
        false,
    );
    let spec = PromptSpec {
        agent: None,
        title: copy.title.to_owned(),
        message: copy.message,
        site: Some(PromptSite {
            icon: None,
            letter: copy.letter,
        }),
        code: None,
        fields: Vec::new(),
        rows: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: Some(copy.decline.to_owned()),
        also: copy.never.map(str::to_owned),
        modal: false,
        takes_focus: false,
    };
    Ok(TabPrompt::show(mtm, &over, &spec, Box::new(|_, _| {})))
}
