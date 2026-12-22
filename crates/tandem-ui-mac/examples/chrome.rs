//! Opens the tandem browser chrome with placeholder pages.
//!
//! ```sh
//! cargo run -p tandem-ui-mac --example chrome
//! cargo run -p tandem-ui-mac --example chrome -- --demo compact --dark
//! cargo run -p tandem-ui-mac --example chrome -- --demo agent --control kept
//! ```
//!
//! `--demo` starts in a given state, for screenshots: `compact`, `peek`,
//! `command`, `edit`, `space`, `closed`, the Closed panel, `closed-row`, the Closed row under the tabs, `closed-bar`, the closed list in the command bar, `agent`, `trail`, an agent tab with its steps, `rail`, its panel folded, `approval`, an agent asking in its panel before it completes a booking, `approval-rail`, the same asking on a card while the panel is folded, `approval-answered`, the same once allowed, `replay`, its replay
//! playing, `site-you`, `site-asks`, `site-card` and `site-working`, the website's hero, `site-hero`, its everyday window, `quick`, a link from another app in a quick
//! window, `shortcuts`, a Settings pane with sample data, `updates`, the About pane with the update and licenses rows, `site-rules`, the agents page's rules, `connect`, its Connect an agent, `welcome-import`, `welcome-essentials`, `welcome-agents` and `welcome-default_browser`, the steps of the welcome, `panel` and
//! `panel-float`, web panels beside or over the page, `agents`, the agents page, `glance`, a
//! Shift-clicked link previewed over the page, or `notice` and
//! `notice-more`, the protected media notice and its explanation, `sign-in` and
//! `sign-in-many`, the FedCM sign-in chooser with one account and with several, `downloads`, one
//! of your downloads running, one done and one failed, with a few closed tabs, or
//! `key-unreachable`, `key-lost` and `key-lost-passwords`, the alerts of a launch
//! without its key, only with `--snapshot`, `feedback`, `feedback-sending`, `feedback-sent`,
//! `feedback-failed` and `feedback-unavailable`, the Send feedback window, only with `--snapshot`,
//! `downloads-list`, the same with the Downloads list open, `landing`, the window as the welcome leaves it after adding Essentials and a Pinned folder, `many-tabs`, thirty more tabs than fit, or `many-tabs-end`, the same scrolled to the last. `--icons <dir>`
//! gives the website hero's tabs favicons from `<dir>/<host>.png`. `--agent <name>` names the
//! agent in `trail`, `rail` and the approval demos, as its MCP client would. `--query <text>` types
//! `<text>` into the `command` demo's bar. `--dark` and `--light` force an appearance. `--compact` folds the sidebar away in any demo, and `--peek` folds it and shows it peeking.
//! `--page <rrggbb>` gives the page that color, seen through its tab.
//! `--width <pt>` sets the sidebar's width, such as 180 for the narrowest.
//! `--side left|right|top` puts the sidebar on that edge, or across the top as
//! the tab strip. `--account out|in` turns the tandem account on, signed out or
//! signed in, for its button on the tool shelf. `--needs-you` puts the needs-you
//! dot on the agents button. `--update-ready` shows tandem 0.2.0 ready to install:
//! its button on the tool shelf and its toast. `hold-left` and `hold-right` hold a
//! tab over that side of the page, before it is let go. `tab-card` rests the pointer
//! on a tab. `--snapshot <path>` draws the window to a PNG and quits, and with
//! `--accessibility` also logs what VoiceOver finds in it. It never shows the
//! window or takes focus, and needs no screen recording permission.

#[cfg(target_os = "macos")]
#[path = "support/agents_demo.rs"]
mod agents_demo;
#[cfg(target_os = "macos")]
#[path = "support/connect_demo.rs"]
mod connect_demo;
#[cfg(target_os = "macos")]
#[path = "support/downloads_demo.rs"]
mod downloads_demo;
#[cfg(target_os = "macos")]
#[path = "support/feedback_demo.rs"]
mod feedback_demo;
#[cfg(target_os = "macos")]
#[path = "support/fonts.rs"]
mod fonts;
#[cfg(target_os = "macos")]
#[path = "support/key_demo.rs"]
mod key_demo;
#[cfg(target_os = "macos")]
#[path = "support/notice_demo.rs"]
mod notice_demo;
#[cfg(target_os = "macos")]
#[path = "support/page_color.rs"]
mod page_color;
#[cfg(target_os = "macos")]
#[path = "support/panel_demo.rs"]
mod panel_demo;
#[cfg(target_os = "macos")]
#[path = "support/passwords_demo.rs"]
mod passwords_demo;
#[cfg(target_os = "macos")]
#[path = "support/replay_demo.rs"]
mod replay_demo;
#[cfg(target_os = "macos")]
#[path = "support/settings_demo.rs"]
mod settings_demo;
#[cfg(target_os = "macos")]
#[path = "support/settle.rs"]
mod settle;
#[cfg(target_os = "macos")]
#[path = "support/sign_in_demo.rs"]
mod sign_in_demo;
#[cfg(target_os = "macos")]
#[path = "support/site_demo.rs"]
mod site_demo;
#[cfg(target_os = "macos")]
#[path = "support/tabs_demo.rs"]
mod tabs_demo;

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use tandem_ui_mac::mac::{BrowserChrome, PlaceholderContent};
    use tandem_ui_mac::model::{Browser, Command, Section};

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    fonts::register();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let demo = args
        .iter()
        .position(|a| a == "--demo")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let snapshot_path = args
        .iter()
        .position(|a| a == "--snapshot")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let dark = if args.iter().any(|a| a == "--dark") {
        Some(true)
    } else if args.iter().any(|a| a == "--light") {
        Some(false)
    } else {
        None
    };

    let mtm = MainThreadMarker::new().context("the chrome must run on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    // A snapshot never goes on screen: no Dock icon, no focus, no window shown.
    app.setActivationPolicy(if snapshot_path.is_some() {
        NSApplicationActivationPolicy::Prohibited
    } else {
        NSApplicationActivationPolicy::Regular
    });

    if let (Some(notice), Some(path)) = (
        demo.as_deref().and_then(key_demo::notice),
        snapshot_path.as_deref(),
    ) {
        let alert = key_demo::alert(mtm, &app, &notice, dark);
        settle::settle(std::time::Duration::from_millis(200));
        return snapshot(&alert.window(), path);
    }

    if let (Some(phase), Some(path)) = (
        demo.as_deref().and_then(feedback_demo::phase),
        snapshot_path.as_deref(),
    ) {
        let form = feedback_demo::form(mtm, &app, phase, dark);
        settle::settle(std::time::Duration::from_millis(200));
        return snapshot(form.window(), path);
    }

    let icons = args
        .iter()
        .position(|a| a == "--icons")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let mut browser = if let Some(step) = demo.as_deref().filter(|d| site_demo::STEPS.contains(d)) {
        site_demo::browser(icons.as_deref(), step).context("could not build the site tabs")?
    } else {
        demo_browser().context("could not build the demo tabs")?
    };
    // A private window starts empty, with one space and no agents. Add
    // `--demo` to draw one with the demo's tabs.
    let private = args.iter().any(|a| a == "--private");
    if private && demo.is_none() {
        browser = tandem_ui_mac::model::Browser::new("Private");
    }
    if demo.as_deref() == Some("landing") {
        browser = landing_browser()?;
    }
    // A first run: nothing in the sidebar until the welcome puts it there.
    if demo.as_deref().is_some_and(|d| d.starts_with("welcome-")) {
        browser = Browser::new("Personal");
    }
    if let Some(which @ ("many-tabs" | "many-tabs-end")) = demo.as_deref() {
        many_tabs(&mut browser, which == "many-tabs-end")?;
    }
    if demo.as_deref().is_some_and(|d| d.starts_with("split")) {
        split_tabs(&mut browser)?;
    }
    // The agent the trail demo shows, as its MCP client names it.
    let agent = args
        .iter()
        .position(|a| a == "--agent")
        .and_then(|i| args.get(i + 1))
        .map_or("claude", String::as_str);
    if matches!(demo.as_deref(), Some("trail" | "rail")) {
        tabs_demo::trail(&mut browser, agent)?;
    }
    if let Some(which @ ("approval" | "approval-rail" | "approval-answered")) = demo.as_deref() {
        tabs_demo::approval(&mut browser, agent, which == "approval-answered")?;
    }
    if demo.as_deref() == Some("replay") {
        replay_demo::replay_tab(&mut browser)?;
    }
    if matches!(
        demo.as_deref(),
        Some("closed" | "closed-row" | "closed-bar" | "downloads" | "downloads-list")
    ) {
        tabs_demo::closed(&mut browser, agent)?;
    }
    if demo.as_deref() == Some("agent") {
        // Show the tab the agent is driving.
        let driving = browser.active_space().section(Section::Agents)[0];
        browser.activate(driving)?;
        // `--control human` or `--control kept`: you took it, or keep it.
        let control = args
            .iter()
            .position(|a| a == "--control")
            .and_then(|i| args.get(i + 1));
        match control.map(String::as_str) {
            Some("human") => browser.set_control(driving, tandem_core::Control::Human)?,
            Some("kept") => browser.set_control(driving, tandem_core::Control::Kept)?,
            _ => {}
        }
    }
    // The shell lights the agents button while any agent waits on the human.
    let needs_you = browser.tabs().any(|t| {
        t.agent.as_ref().is_some_and(|a| {
            !a.done
                && matches!(
                    a.control,
                    tandem_core::Control::AwaitingHuman { .. }
                        | tandem_core::Control::AwaitingApproval { .. }
                )
        })
    });
    // The tab a `glance` demo opens its preview over.
    let opener = browser.active_tab().map(|t| t.id);
    let content = PlaceholderContent::new();
    let browsers = content.browsers();
    // The account's button on the shelf, as the app sets it at launch.
    match args
        .iter()
        .position(|a| a == "--account")
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
    {
        Some("in") => tandem_ui_mac::model::account::set_signed_in("ada@example.com".to_owned()),
        Some("out") => tandem_ui_mac::model::account::set_state(
            tandem_ui_mac::model::account::AccountState::SignedOut,
        ),
        _ => {}
    }
    // A new version downloaded and waiting, as the updater marks it.
    let update_ready = args.iter().any(|a| a == "--update-ready");
    if update_ready {
        tandem_ui_mac::model::update::set_ready("0.2.0");
    }
    let chrome = BrowserChrome::new(mtm, browser, Box::new(content));
    if update_ready {
        chrome.update_ready("0.2.0");
    }
    if args.iter().any(|a| a == "--needs-you") {
        chrome.set_agents_need_you(true);
    }
    chrome.install_menu(&app);
    chrome.set_quit_on_close(true);
    chrome.set_dark_mode(dark);
    if private {
        // After the forced mode: a private window is always dark.
        chrome.style_as(tandem_ui_mac::model::WindowKind::Private);
    }
    chrome.set_agents_need_you(needs_you);
    let side = args
        .iter()
        .position(|a| a == "--side")
        .and_then(|i| args.get(i + 1))
        .map(|s| match s.as_str() {
            "right" => tandem_settings::SidebarSide::Right,
            "top" => tandem_settings::SidebarSide::Top,
            _ => tandem_settings::SidebarSide::Left,
        });
    if let Some(side) = side {
        chrome.set_appearance(
            tandem_settings::AppearanceSettings {
                sidebar_side: side,
                ..Default::default()
            }
            .into(),
        );
    }
    // A sidebar width comes with a session. This one lives in a temp folder.
    let width = args
        .iter()
        .position(|a| a == "--width")
        .and_then(|i| args.get(i + 1))
        .and_then(|w| w.parse::<f64>().ok());
    let session_dir = match width {
        Some(width) => {
            let dir =
                std::env::temp_dir().join(format!("tandem-chrome-demo-{}", std::process::id()));
            std::fs::create_dir_all(&dir)?;
            let mut sidebar = tandem_ui_mac::model::Sidebar::default();
            sidebar.set_width(width);
            chrome.save_session_to(
                tandem_ui_mac::store::SessionStore::start(&dir)?.window(),
                Some(sidebar),
            );
            Some(dir)
        }
        None => None,
    };
    if snapshot_path.is_none() {
        chrome.show();
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    // Any demo can also start with the sidebar folded away, or folded and peeking.
    let peek = args.iter().any(|a| a == "--peek");
    if peek || args.iter().any(|a| a == "--compact") {
        chrome.perform(Command::ToggleCompact);
        chrome.set_sidebar_peek(peek);
    }
    match demo.as_deref() {
        Some(which @ ("hold-left" | "hold-right")) => hold_tab(&chrome, which == "hold-left"),
        Some("tab-card") => rest_on_tab(&chrome),
        Some("split-out") => pull_out_tab(&chrome),
        Some("compact") => chrome.perform(Command::ToggleCompact),
        Some("peek") => {
            chrome.perform(Command::ToggleCompact);
            chrome.set_sidebar_peek(true);
        }
        Some("command") => {
            chrome.perform(Command::NewTab);
            let query = args
                .iter()
                .position(|a| a == "--query")
                .and_then(|i| args.get(i + 1))
                .map_or("git", String::as_str);
            chrome.set_command_query(query);
        }
        // As the welcome leaves after adding pages: the sidebar out, the bar open.
        Some("landing") => chrome.perform(Command::NewTab),
        Some("edit") => chrome.perform(Command::EditUrl),
        Some("space") => chrome.perform(Command::SelectSpace(2)),
        Some("closed") => chrome.perform(Command::ShowClosedTabs),
        Some("closed-row") => {}
        Some("closed-bar") => {
            chrome.perform(Command::ToggleCompact);
            chrome.perform(Command::ShowClosedTabs);
        }
        Some(
            "agent" | "trail" | "site-hero" | "site-you" | "site-asks" | "site-card"
            | "site-working" | "quick" | "notice" | "notice-more" | "shortcuts" | "updates"
            | "site-rules" | "connect" | "agents" | "approval" | "approval-answered" | "many-tabs"
            | "many-tabs-end" | "save-password",
        ) => {}
        Some(which) if which.starts_with("passwords") || which.starts_with("welcome-") => {}
        Some(which @ ("panel" | "panel-float")) => {
            panel_demo::open(&chrome, which == "panel-float");
        }
        Some("rail" | "approval-rail") => chrome.toggle_agent_panel(),
        Some("glance") => {
            if let Some(opener) = opener {
                chrome.open_glance(
                    opener,
                    "https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html",
                );
            }
        }
        Some("downloads") => downloads_demo::add(&chrome),
        Some("downloads-list") => {
            downloads_demo::add(&chrome);
            chrome.perform(Command::ShowDownloads);
        }
        Some("replay") => {
            // Its own folder, never a running tandem's.
            chrome.set_replay_dir(std::env::temp_dir().join("tandem-replay-demo"));
            chrome.open_replay();
        }
        Some(other) => tracing::warn!(demo = other, "unknown demo state"),
        None => {}
    }
    if let Some(color) = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
    {
        page_color::show(&chrome, &browsers, color);
    }
    if let Some(window) = chrome.window() {
        tracing::info!(window = window.windowNumber(), "chrome window open");
    }

    // A link from another app, in its quick window. The snapshot draws that window.
    let quick = (demo.as_deref() == Some("quick"))
        .then(|| {
            chrome.open_quick_link(
                "https://www.figma.com/design/tandem/Quick-window",
                snapshot_path.is_none(),
            )
        })
        .flatten();

    let settings = match demo.as_deref() {
        Some("shortcuts") => Some(settings_demo::shortcuts(mtm, &chrome)?),
        Some(which) if which.starts_with("passwords") => {
            Some(passwords_demo::show(mtm, &chrome, which)?)
        }
        Some("updates") => Some(settings_demo::updates(mtm, &chrome)?),
        Some("link-rules") => Some(settings_demo::link_rules(mtm, &chrome)?),
        Some(which) if which.starts_with("welcome-") => Some(settings_demo::welcome(
            mtm,
            &chrome,
            which.trim_start_matches("welcome-"),
        )?),
        Some(which) if which.starts_with("settings-") => Some(settings_demo::pane(
            mtm,
            &chrome,
            which.trim_start_matches("settings-"),
        )?),
        _ => None,
    };

    let agents = match demo.as_deref() {
        Some("agents") => Some((agents_demo::show(mtm, &chrome)?, None)),
        Some("connect") => {
            let (page, dir) = agents_demo::connect(mtm, &chrome)?;
            Some((page, Some(dir)))
        }
        Some("site-rules") => {
            let (page, profile) = agents_demo::site_rules(mtm, &chrome)?;
            Some((page, Some(profile)))
        }
        _ => None,
    };

    let notice = match demo.as_deref() {
        Some("save-password") => {
            let window = chrome.window().context("the chrome has no window")?;
            Some(passwords_demo::save_card(mtm, &window, &browsers)?)
        }
        Some(which @ ("sign-in" | "sign-in-many")) => {
            let window = chrome.window().context("the chrome has no window")?;
            Some(sign_in_demo::show(
                mtm,
                &window,
                &browsers,
                which == "sign-in-many",
            )?)
        }
        Some(which @ ("notice" | "notice-more")) => {
            let window = chrome.window().context("the chrome has no window")?;
            Some(notice_demo::show(
                mtm,
                &window,
                &browsers,
                which == "notice-more",
            )?)
        }
        _ => None,
    };
    if let Some(path) = snapshot_path {
        let window = match &quick {
            Some(window) => window.clone(),
            None => chrome.window().context("the chrome has no window")?,
        };
        // Let deferred layout, appearance changes and animations settle first.
        settle::settle(std::time::Duration::from_millis(600));
        snapshot(&window, &path)?;
        tracing::info!(%path, "snapshot written");
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("tandem-replay-demo"));
        if let Some(dir) = session_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Ok(());
    }

    app.run();
    if let Some(dir) = session_dir {
        let _ = std::fs::remove_dir_all(dir);
    }
    drop(settings);
    drop(agents);
    drop(notice);
    drop(chrome);
    return Ok(());

    // Two splits: two of your tabs, on the page, and a pinned tab with an agent's.
    fn split_tabs(browser: &mut tandem_ui_mac::model::Browser) -> anyhow::Result<()> {
        for i in 0..3 {
            browser.open_tab(format!("https://example{i}.test/"), format!("Example {i}"));
        }
        let space = browser.active_space();
        let (pinned, tabs) = (space.pinned().to_vec(), space.tabs().to_vec());
        let agents = space.section(Section::Agents).to_vec();
        if let (Some(pinned), Some(agent)) = (pinned.last(), agents.first()) {
            browser.split(*pinned, *agent)?;
        }
        if let [first, .., last] = tabs[..] {
            browser.split(first, last)?;
            browser.activate(first)?;
        }
        Ok(())
    }

    // Pulls the active tab's row off its split's block, and holds it there.
    fn pull_out_tab(chrome: &BrowserChrome) {
        let Some(browser) = chrome.browser() else {
            return;
        };
        if let (Some(tab), Some(window)) = (browser.active_tab(), chrome.window()) {
            chrome.hold_tab_at(tab.id, 100.0, window.frame().size.height * 0.75);
        }
    }

    // Holds the first tab that is not showing over one side of the page.
    fn hold_tab(chrome: &BrowserChrome, left: bool) {
        let (Some(browser), Some(window)) = (chrome.browser(), chrome.window()) else {
            return;
        };
        let active = browser.active_tab().map(|t| t.id);
        let tabs = browser.active_space().section(Section::Tabs);
        let size = window.frame().size;
        let x = size.width * if left { 0.36 } else { 0.86 };
        if let Some(tab) = tabs.iter().find(|t| Some(**t) != active) {
            chrome.hold_tab_at(*tab, x, size.height * 0.4);
            // The slide starts once the first frame is out.
            settle::settle(std::time::Duration::from_secs(1));
        }
    }

    // Rests the pointer on the first tab that is not showing, until its card comes.
    fn rest_on_tab(chrome: &BrowserChrome) {
        let Some(browser) = chrome.browser() else {
            return;
        };
        let active = browser.active_tab().map(|t| t.id);
        let tabs = browser.active_space().section(Section::Tabs);
        if let Some(tab) = tabs.iter().find(|t| Some(**t) != active) {
            chrome.rest_on_tab(*tab);
            settle::settle(std::time::Duration::from_millis(1200));
        }
    }

    // Draws the window's content into a PNG. AppKit marks these calls unsafe.
    #[allow(unsafe_code)]
    fn snapshot(window: &objc2_app_kit::NSWindow, path: &str) -> anyhow::Result<()> {
        use objc2_app_kit::NSBitmapImageFileType;
        use objc2_foundation::NSDictionary;

        let view = window
            .contentView()
            .context("the window has no content view")?;
        view.layoutSubtreeIfNeeded();
        window.displayIfNeeded();
        let bounds = view.bounds();
        let rep = view
            .bitmapImageRepForCachingDisplayInRect(bounds)
            .context("could not make a bitmap")?;
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        // SAFETY: an empty property dictionary is valid for PNG.
        let data = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }
        .context("could not encode the PNG")?;
        std::fs::write(path, data.to_vec()).context("could not write the snapshot")?;
        if std::env::args().any(|a| a == "--accessibility") {
            accessibility_tree(&view, 0);
        }
        Ok(())
    }

    // Logs what VoiceOver would find in the window, read from inside the app, so
    // labels can be checked without turning VoiceOver on: every element's role,
    // label and value, indented by depth.
    #[allow(unsafe_code)]
    fn accessibility_tree(node: &objc2::runtime::AnyObject, depth: usize) {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        use objc2_foundation::{NSArray, NSString};

        // SAFETY: NSAccessibility getters every view and element answers.
        let element: bool = unsafe { msg_send![node, isAccessibilityElement] };
        let role: Option<Retained<NSString>> = unsafe { msg_send![node, accessibilityRole] };
        let label: Option<Retained<NSString>> = unsafe { msg_send![node, accessibilityLabel] };
        let value: Option<Retained<AnyObject>> = unsafe { msg_send![node, accessibilityValue] };
        let mut depth = depth;
        if element {
            // SAFETY: every object answers description with a string.
            let value = value
                .map(|v| unsafe { msg_send![&*v, description] })
                .map(|d: Retained<NSString>| d.to_string())
                .unwrap_or_default();
            tracing::info!(
                target: "accessibility",
                "{:indent$}{} \"{}\" {}",
                "",
                role.map(|r| r.to_string()).unwrap_or_default(),
                label.map(|l| l.to_string()).unwrap_or_default(),
                value,
                indent = depth * 2
            );
            depth += 1;
        }
        // SAFETY: as above.
        let children: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![node, accessibilityChildren] };
        for child in children.iter().flat_map(|c| c.iter()) {
            accessibility_tree(&child, depth);
        }
    }

    // Thirty more tabs than the sidebar shows. `end` makes the last one active,
    // so the list scrolls down to it.
    fn many_tabs(b: &mut Browser, end: bool) -> anyhow::Result<()> {
        let space = b.active_space().id();
        let mut last = None;
        for i in 1..=30 {
            let url = format!("https://example.com/page-{i}");
            last = Some(b.add_tab(space, Section::Tabs, &url, format!("Page {i}"), false)?);
        }
        if let (true, Some(last)) = (end, last) {
            b.activate(last)?;
        }
        Ok(())
    }

    // Spaces and tabs to look at.
    /// A first run once the welcome added Essentials and an imported folder:
    /// nothing open yet.
    fn landing_browser() -> anyhow::Result<Browser> {
        let mut b = Browser::new("Personal");
        for (url, title) in [
            ("https://mail.google.com/", "Gmail"),
            ("https://calendar.google.com/", "Calendar"),
            ("https://github.com/", "GitHub"),
            ("https://www.notion.so/", "Notion"),
            ("https://www.figma.com/", "Figma"),
            ("https://www.youtube.com/", "YouTube"),
        ] {
            b.add_essential_page(url, title);
        }
        // As the welcome's import does, through the same model call.
        let page = |url: &str, title: &str| tandem_ui_mac::model::import_setup::SetupPage {
            url: url.to_owned(),
            title: title.to_owned(),
        };
        b.apply_import(&tandem_ui_mac::model::import_setup::ImportSetup {
            folders: vec![tandem_ui_mac::model::import_setup::SetupFolder {
                name: "Bookmarks bar".to_owned(),
                pages: vec![
                    page("https://news.ycombinator.com/", "Hacker News"),
                    page("https://doc.rust-lang.org/book/", "The Rust Book"),
                    page("https://developer.apple.com/documentation/appkit", "AppKit"),
                ],
            }],
            ..Default::default()
        });
        Ok(b)
    }

    fn demo_browser() -> anyhow::Result<Browser> {
        let mut b = Browser::new("Personal");
        let personal = b.active_space().id();
        let work = b.add_space("Work");
        let research = b.add_space("Research");
        for (space, section, url, title) in [
            (
                personal,
                Section::Essentials,
                "https://mail.example.com/",
                "Mail",
            ),
            (
                personal,
                Section::Essentials,
                "https://calendar.example.com/",
                "Calendar",
            ),
            (
                personal,
                Section::Pinned,
                "https://music.example.com/",
                "Music",
            ),
            (
                personal,
                Section::Pinned,
                "https://notes.example.com/",
                "Notes",
            ),
            (
                personal,
                Section::Tabs,
                "https://news.ycombinator.com/",
                "Hacker News",
            ),
            (
                personal,
                Section::Tabs,
                "https://www.rust-lang.org/",
                "Rust Programming Language",
            ),
            (
                personal,
                Section::Tabs,
                "https://docs.rs/objc2",
                "objc2 - Rust",
            ),
            (
                personal,
                Section::Tabs,
                "https://en.wikipedia.org/wiki/Arc",
                "Arc - Wikipedia",
            ),
            (work, Section::Pinned, "https://github.com/", "GitHub"),
            (work, Section::Pinned, "https://linear.app/", "Linear"),
            (
                work,
                Section::Tabs,
                "https://github.com/Benglennon123/tandem",
                "tandem",
            ),
            (
                work,
                Section::Tabs,
                "https://developer.apple.com/documentation/appkit",
                "AppKit",
            ),
            (
                work,
                Section::Tabs,
                "https://bitbucket.org/chromiumembedded/cef",
                "CEF",
            ),
            (research, Section::Tabs, "https://arxiv.org/", "arXiv"),
            (
                research,
                Section::Tabs,
                "https://scholar.google.com/",
                "Google Scholar",
            ),
        ] {
            b.add_tab(space, section, url, title, false)?;
        }
        // Music and Notes share a folder in the Pinned section.
        let later: Vec<_> = b.active_space().pinned().to_vec();
        b.new_folder(&later, Section::Pinned, Some("Later"))?;
        // Two Rust pages share a folder in the tab list.
        let rust: Vec<_> = b.active_space().tabs()[1..3].to_vec();
        b.new_folder(&rust, Section::Tabs, Some("Rust"))?;
        // Two agent tabs: one an agent is driving, one where it asked for help.
        b.open_agent_tab("claude", "https://www.amazon.com/", "Amazon.com");
        let blocked = b.open_agent_tab("claude", "https://accounts.example.com/login", "Sign in");
        b.set_control(
            blocked,
            tandem_core::Control::AwaitingHuman {
                reason: "sign in to continue".to_owned(),
            },
        )?;
        let first = b.active_space().tabs()[0];
        b.activate(first)?;
        Ok(b)
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    tracing::error!("the chrome example runs on macOS only");
}
