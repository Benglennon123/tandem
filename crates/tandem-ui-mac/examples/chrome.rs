//! Opens the tandem browser chrome with placeholder pages.
//!
//! ```sh
//! cargo run -p tandem-ui-mac --example chrome
//! cargo run -p tandem-ui-mac --example chrome -- --demo compact --dark
//! ```
//!
//! `--demo` starts in a given state, for screenshots: `compact`, `peek`,
//! `command`, `edit`, `space`, `closed`, the Closed panel, `closed-row`, the Closed row under the tabs, `closed-bar`, the closed list in the command bar, `agent`, `trail`, an agent tab with its steps, `rail`, its panel folded, `replay`, its replay
//! playing, `site`, the website's hero, `quick`, a link from another app in a quick
//! window, `shortcuts`, a Settings pane with sample data, `site-rules`, the agents page's rules, `panel` and
//! `panel-float`, web panels beside or over the page, `agents`, the agents page, or `notice` and
//! `notice-more`, the protected media notice and its explanation, or `downloads`, one
//! of your downloads running and one done, with a few closed tabs. `--icons <dir>`
//! gives the `site` tabs favicons from `<dir>/<host>.png`. `--agent <name>` names the
//! agent in `trail` and `rail`, as its MCP client would. `--dark` and `--light` force an appearance.
//! `--width <pt>` sets the sidebar's width, such as 180 for the narrowest.
//! `--side left|right|top` puts the sidebar on that edge, or across the top as
//! the tab strip. `--snapshot <path>` draws the window to a PNG and quits. It never shows the
//! window or takes focus, and needs no screen recording permission.

#[cfg(target_os = "macos")]
#[path = "support/agents_demo.rs"]
mod agents_demo;
#[cfg(target_os = "macos")]
#[path = "support/notice_demo.rs"]
mod notice_demo;
#[cfg(target_os = "macos")]
#[path = "support/panel_demo.rs"]
mod panel_demo;
#[cfg(target_os = "macos")]
#[path = "support/replay_demo.rs"]
mod replay_demo;
#[cfg(target_os = "macos")]
#[path = "support/settings_demo.rs"]
mod settings_demo;
#[cfg(target_os = "macos")]
#[path = "support/site_demo.rs"]
mod site_demo;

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

    let icons = args
        .iter()
        .position(|a| a == "--icons")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let mut browser = if demo.as_deref() == Some("site") {
        site_demo::browser(icons.as_deref()).context("could not build the site tabs")?
    } else {
        demo_browser().context("could not build the demo tabs")?
    };
    // The agent the trail demo shows, as its MCP client names it.
    let agent = args
        .iter()
        .position(|a| a == "--agent")
        .and_then(|i| args.get(i + 1))
        .map_or("claude", String::as_str);
    if matches!(demo.as_deref(), Some("trail" | "rail")) {
        trail_demo(&mut browser, agent)?;
    }
    if demo.as_deref() == Some("replay") {
        replay_demo::replay_tab(&mut browser)?;
    }
    if matches!(
        demo.as_deref(),
        Some("closed" | "closed-row" | "closed-bar" | "downloads")
    ) {
        closed_demo(&mut browser, agent)?;
    }
    if demo.as_deref() == Some("agent") {
        // Show the tab the agent is driving.
        let driving = browser.active_space().section(Section::Agents)[0];
        browser.activate(driving)?;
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
    let content = PlaceholderContent::new();
    let browsers = content.browsers();
    let chrome = BrowserChrome::new(mtm, browser, Box::new(content));
    chrome.install_menu(&app);
    chrome.set_quit_on_close(true);
    chrome.set_dark_mode(dark);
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
            chrome.save_session_to(tandem_ui_mac::store::SessionStore::start(&dir)?, sidebar);
            Some(dir)
        }
        None => None,
    };
    if snapshot_path.is_none() {
        chrome.show();
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    match demo.as_deref() {
        Some("compact") => chrome.perform(Command::ToggleCompact),
        Some("peek") => {
            chrome.perform(Command::ToggleCompact);
            chrome.set_sidebar_peek(true);
        }
        Some("command") => {
            chrome.perform(Command::NewTab);
            chrome.set_command_query("git");
        }
        Some("edit") => chrome.perform(Command::EditUrl),
        Some("space") => chrome.perform(Command::SelectSpace(2)),
        Some("closed") => chrome.perform(Command::ShowClosedTabs),
        Some("closed-row") => {}
        Some("closed-bar") => {
            chrome.perform(Command::ToggleCompact);
            chrome.perform(Command::ShowClosedTabs);
        }
        Some(
            "agent" | "trail" | "site" | "quick" | "notice" | "notice-more" | "shortcuts"
            | "site-rules" | "agents",
        ) => {}
        Some(which @ ("panel" | "panel-float")) => {
            panel_demo::open(&chrome, which == "panel-float");
        }
        Some("rail") => chrome.toggle_agent_panel(),
        Some("downloads") => downloads_demo(&chrome),
        Some("replay") => {
            // Its own folder, never a running tandem's.
            chrome.set_replay_dir(std::env::temp_dir().join("tandem-replay-demo"));
            chrome.open_replay();
        }
        Some(other) => tracing::warn!(demo = other, "unknown demo state"),
        None => {}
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
        _ => None,
    };

    let agents = match demo.as_deref() {
        Some("agents") => Some((agents_demo::show(mtm, &chrome)?, None)),
        Some("site-rules") => {
            let (page, profile) = agents_demo::site_rules(mtm, &chrome)?;
            Some((page, Some(profile)))
        }
        _ => None,
    };

    let notice = match demo.as_deref() {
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
        settle(std::time::Duration::from_millis(600));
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

    // One of your downloads part way, and one an agent finished.
    fn downloads_demo(chrome: &BrowserChrome) {
        use std::path::PathBuf;
        use tandem_ui_mac::model::downloads::{DownloadId, DownloadStatus, DownloadUpdate};
        const MB: u64 = 1024 * 1024;
        let update = |id, name: &str, received, status| DownloadUpdate {
            id: DownloadId(id),
            path: PathBuf::from("/Users/me/Downloads").join(name),
            received,
            total: Some(10 * MB),
            status,
        };
        chrome.download_changed(
            None,
            update(1, "invoice-2026-11.pdf", 10 * MB, DownloadStatus::Done),
        );
        chrome.download_changed(
            None,
            update(
                2,
                "quarterly-report.pdf",
                4 * MB,
                DownloadStatus::InProgress,
            ),
        );
    }

    // Runs the main run loop for a while, so queued work and animations finish.
    fn settle(time: std::time::Duration) {
        use objc2_foundation::{NSDate, NSRunLoop};
        let until = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
        NSRunLoop::currentRunLoop().runUntilDate(&until);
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
        Ok(())
    }

    // Spaces and tabs to look at.
    // An agent tab that searched Wikipedia, shown with its trail.
    fn trail_demo(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
        use tandem_core::trail::{Step, Target};

        let tab = b.open_agent_tab(
            agent,
            "https://en.wikipedia.org/wiki/Tandem_bicycle#History",
            "Tandem bicycle - Wikipedia",
        );
        let wiki = "en.wikipedia.org/wiki";
        for step in [
            Step::Went {
                to: format!("{wiki}/Main_Page"),
            },
            Step::Landed {
                title: "Wikipedia, the free encyclopedia".into(),
                place: format!("{wiki}/Main_Page"),
            },
            Step::Read,
            Step::Typed {
                into: Some(Target::new("searchbox", "Search Wikipedia")),
                text: Some("tandem bicycle".into()),
                submitted: true,
            },
            Step::Landed {
                title: "Tandem bicycle - Wikipedia".into(),
                place: format!("{wiki}/Tandem_bicycle"),
            },
            Step::Read,
            Step::Clicked {
                target: Some(Target::new("link", "History")),
            },
            Step::Read,
        ] {
            b.push_step(tab, step)?;
        }
        b.activate(tab)?;
        Ok(())
    }

    // Closes a few tabs: two of yours, one an agent closed, two archived and one
    // in another space, so the recently closed list shows every kind.
    fn closed_demo(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
        let home = b.active_space_index();
        anyhow::ensure!(b.switch_space(1), "the demo has a Work space");
        let work = b.open_tab("https://linear.app/team/issues", "Issues · Linear");
        b.close(work)?;
        anyhow::ensure!(b.switch_space(home), "the demo has a first space");
        let old = [
            b.open_tab(
                "https://en.wikipedia.org/wiki/Tandem_bicycle",
                "Tandem bicycle",
            ),
            b.open_tab("https://www.bbc.co.uk/weather", "BBC Weather"),
        ];
        b.close_many(&old);
        b.mark_archived(&old);
        let mine = b.open_tab(
            "https://doc.rust-lang.org/book/",
            "The Rust Programming Language",
        );
        b.close(mine)?;
        let theirs = b.open_agent_tab(agent, "https://github.com/tandem/pulls", "Pull requests");
        b.close(theirs)?;
        b.mark_closed_by_agent(theirs);
        let last = b.open_tab("https://news.ycombinator.com/", "Hacker News");
        b.close(last)?;
        Ok(())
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
