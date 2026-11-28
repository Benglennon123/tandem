//! The sidebar pages: creating rows, their text, their fills and their frames.

use super::*;

/// Views for one space's page in the sidebar.
pub(super) struct PageViews {
    pub(super) view: Retained<Surface>,
    pub(super) header: Retained<NSTextField>,
    /// The recessed panel behind the agent tabs.
    pub(super) tray: Retained<Surface>,
    /// Carries the active row to the sidebar's edge, so it joins the page.
    pub(super) bridge: Retained<Surface>,
    pub(super) rows: HashMap<SidebarItem, RowViews>,
}

impl State {
    pub(super) fn active_page_view(&self) -> Option<Retained<Surface>> {
        let id = self.browser.active_space().id();
        self.ui.pages.get(&id).map(|p| p.view.clone())
    }

    pub(super) fn active_row(&self, item: SidebarItem) -> Option<&RowViews> {
        let id = self.browser.active_space().id();
        self.ui.pages.get(&id)?.rows.get(&item)
    }

    pub(super) fn sync_pages(&mut self, chrome: &ChromeLayout) {
        let mtm = self.mtm;
        let width = chrome.sidebar.width;
        let spaces = self.browser.spaces();

        // Pages.
        self.ui.pages.retain(|id, page| {
            let keep = spaces.iter().any(|s| s.id() == *id);
            if !keep {
                page.view.removeFromSuperview();
            }
            keep
        });
        for space in spaces {
            let page = self.ui.pages.entry(space.id()).or_insert_with(|| {
                let view = Surface::new(mtm, Fill::Clear, 0.0);
                // Behind every row, so rows draw over them.
                let tray = Surface::new(mtm, Fill::Tray, radius::SHEET);
                tray.setHidden(true);
                view.addSubview(&tray);
                let bridge = Surface::new(mtm, Fill::Sheet, 0.0);
                bridge.setHidden(true);
                view.addSubview(&bridge);
                // The space you are in reads as a title, not a hint.
                let header = label(mtm, space.name(), text::TITLE, Face::Ui, Color::Ink);
                view.addSubview(&header);
                self.ui.pages_clip.addSubview(&view);
                PageViews {
                    view,
                    header,
                    tray,
                    bridge,
                    rows: HashMap::new(),
                }
            });
            set_text(&page.header, space.name());

            let layout = layout::layout_space(
                space,
                self.browser.essentials(),
                |t| self.browser.agent_name(t),
                width,
            );
            page.rows.retain(|item, row| {
                let keep = layout.items.iter().any(|(i, _)| i == item);
                if !keep {
                    row.root.removeFromSuperview();
                }
                keep
            });
            for (item, rect) in &layout.items {
                // Tiles live in one view above the pages, see `essentials`.
                if !item.is_tile() && !page.rows.contains_key(item) {
                    let row = build_row(mtm, *item, *rect);
                    row.root.setFrame(ns_rect(*rect));
                    page.view.addSubview(&row.root);
                    page.rows.insert(*item, row);
                }
            }
        }

        // Space dots.
        let count = spaces.len();
        while self.ui.dots.len() > count {
            if let Some(dot) = self.ui.dots.pop() {
                dot.removeFromSuperview();
            }
        }
        while self.ui.dots.len() < count {
            let dot = Surface::new(mtm, Fill::Dot { active: false }, 3.5);
            self.ui.sidebar.addSubview(&dot);
            self.ui.dots.push(dot);
        }
        self.sync_tiles();
    }

    /// Titles, favicons, status and spinners of every row.
    pub(super) fn update_rows(&mut self) {
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            for (item, row) in &page.rows {
                if let SidebarItem::AgentGroup(first) = item {
                    self.update_agent_header(space, *first, row);
                    continue;
                }
                let group = match item {
                    SidebarItem::Header(section) => {
                        Some((space.section(*section).len(), space.is_collapsed(*section)))
                    }
                    SidebarItem::Folder(f) => space.folder(*f).map(|f| {
                        if let Some(title) = &row.title {
                            set_text(title, f.name());
                        }
                        (f.tabs().len(), f.is_collapsed())
                    }),
                    _ => None,
                };
                if let Some((n, collapsed)) = group {
                    if let Some(count) = &row.count {
                        set_text(count, &if n == 0 { String::new() } else { n.to_string() });
                    }
                    if let Some((chevron, shown)) = &row.chevron {
                        let name = if collapsed {
                            "chevron.right"
                        } else {
                            "chevron.down"
                        };
                        if shown.replace(name) != name {
                            chevron.setImage(symbol(name, ICON_TINY, Weight::Medium).as_deref());
                        }
                    }
                    continue;
                }
                let Some(tab) = item.tab().and_then(|t| self.browser.tab(t)) else {
                    continue;
                };
                let title = tab.display_title();
                if let Some(t) = &row.title {
                    set_text(t, &title);
                }
                let shown_icon = self.shown_icon(tab);
                let icon = row
                    .favicon
                    .as_ref()
                    .is_some_and(|(view, shown)| show_favicon(view, shown, shown_icon.as_ref()));
                if let Some(letter) = &row.letter {
                    letter.setHidden(icon);
                    set_text(letter, &tab.badge().to_string());
                    // Agent tabs wear an inverted badge, so they read apart at a glance.
                    let agent = tab.agent.is_some();
                    let ink = if agent { Color::Paper } else { Color::Ink };
                    letter.setTextColor(Some(&color(ink)));
                    if let Some(badge) = &row.badge {
                        let fill = match (icon, agent) {
                            (true, _) => Fill::Clear,
                            (false, true) => Fill::AgentBadge,
                            (false, false) => Fill::Badge,
                        };
                        badge.set_fill(fill);
                    }
                }
                if let Some(status) = &row.status {
                    let text = match &tab.agent {
                        None => String::new(),
                        Some(a) => match a.control {
                            Control::Agent => a.name.clone(),
                            Control::AwaitingHuman { .. } => "needs you".to_owned(),
                            Control::Human => "you".to_owned(),
                        },
                    };
                    set_text(status, &text);
                    // The agent's name speaks in the accent. "needs you" is a status label.
                    let tint = match tab.agent.as_ref().map(|a| &a.control) {
                        Some(Control::Agent) => Color::Accent,
                        Some(Control::AwaitingHuman { .. }) => Color::NeedsYou,
                        _ => Color::Ink3,
                    };
                    status.setTextColor(Some(&color(tint)));
                }
                if let Some(spinner) = &row.spinner {
                    let loading = tab.nav.loading;
                    if spinner.isHidden() == loading {
                        spinner.setHidden(!loading);
                        // SAFETY: both accept a nil sender.
                        unsafe {
                            if loading {
                                spinner.startAnimation(None);
                            } else {
                                spinner.stopAnimation(None);
                            }
                        }
                        if let Some(badge) = &row.badge {
                            badge.setHidden(loading);
                        }
                    }
                }
                row.root.setToolTip(Some(&NSString::from_str(&title)));
            }
        }
        self.update_tile_content();
    }

    pub(super) fn update_fills(&self) {
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            let is_active_space = space.id() == self.browser.active_space().id();
            for (item, row) in &page.rows {
                if matches!(item, SidebarItem::AgentGroup(_)) {
                    continue;
                }
                let selected = item.tab().is_some_and(|t| space.active() == Some(t));
                let hovered = is_active_space
                    && match self.hover {
                        Some(SidebarHit::Item(i)) => i == *item,
                        Some(SidebarHit::Close(t)) => *item == SidebarItem::Tab(t),
                        Some(SidebarHit::Clear(s)) => *item == SidebarItem::Header(s),
                        None => false,
                    };
                let control = item
                    .tab()
                    .and_then(|t| self.browser.tab(t))
                    .and_then(|t| t.agent.as_ref())
                    .map(|a| &a.control);
                // Agent tabs sit in the tray, which takes its own row fills.
                // A dragged tab held over this row: letting go makes a folder.
                let held = self.is_held(*item);
                let hovered = hovered || held;
                row.root.set_fill(match (item, control) {
                    // The hairline never fills. Its "Clear" answers the pointer.
                    (SidebarItem::Header(_), _) => Fill::Clear,
                    (_, Some(_)) => Fill::TrayRow { selected, hovered },
                    _ => Fill::Row { selected, hovered },
                });
                if let (Some(clear), SidebarItem::Header(section)) = (&row.clear, item) {
                    // "Clear" shows at the hairline's end while it is hovered, and
                    // the line stops short of it.
                    let show = hovered && !space.section(*section).is_empty();
                    clear.setHidden(!show);
                    if let Some(line) = &row.rule {
                        let mut frame = line.frame();
                        let room = if show { layout::CLEAR_WIDTH } else { 0.0 };
                        frame.size.width =
                            (row.root.bounds().size.width - 2.0 * space::S8 - room).max(0.0);
                        line.setFrame(frame);
                    }
                    let on = self.hover == Some(SidebarHit::Clear(*section));
                    clear.setTextColor(Some(&color(if on { Color::Ink } else { Color::Ink2 })));
                }
                let driving = matches!(control, Some(Control::Agent));
                let needs = matches!(control, Some(Control::AwaitingHuman { .. }));
                // An agent at work outlines its row in the accent. A row waiting on
                // you shows only its needs-you dot and label.
                row.root.set_outline(if held {
                    Some(Outline {
                        color: Color::Ink,
                        width: HAIRLINE,
                    })
                } else {
                    driving.then_some(Outline {
                        color: Color::Accent,
                        width: HAIRLINE,
                    })
                });
                // The group header names the agent, so a row speaks only when
                // it differs: waiting on you, or in your hands. The status gives
                // way to the close button on hover.
                let show_status = control.is_some() && !driving && !hovered;
                if let Some(status) = &row.status {
                    status.setHidden(!show_status);
                }
                if let (Some(dot), Some(status)) = (&row.pulse, &row.status) {
                    let on = show_status && needs;
                    dot.setHidden(!on);
                    if on {
                        dot.set_fill(Fill::Status(if driving {
                            Color::Accent
                        } else {
                            Color::NeedsYou
                        }));
                        let text_w = text_width(status).min(STATUS_WIDTH);
                        let bounds = row.root.bounds();
                        let x = bounds.size.width - space::S8 - text_w - space::S4 - STATUS_DOT;
                        dot.setFrame(ns_rect(Rect::new(
                            x,
                            ((bounds.size.height - STATUS_DOT) / 2.0).round(),
                            STATUS_DOT,
                            STATUS_DOT,
                        )));
                    }
                    breathe(dot, on && driving);
                }
                if let Some(close) = &row.close {
                    let close_hidden = if control.is_some() {
                        !hovered
                    } else {
                        !hovered && !selected
                    };
                    close.setHidden(close_hidden);
                    let on_close = is_active_space
                        && item
                            .tab()
                            .is_some_and(|t| self.hover == Some(SidebarHit::Close(t)));
                    close.set_fill(Fill::Tool { hovered: on_close });
                }
                if let (Some(speaker), Some(tab)) =
                    (&row.speaker, item.tab().and_then(|t| self.browser.tab(t)))
                {
                    speaker.update(&row.root, tab.audio, tab.agent.is_some(), None);
                    if let Some(marker) = &row.marker {
                        marker.update(
                            &row.root,
                            tab.left_pinned_page(),
                            tab.audio.shown(),
                            row.title.as_deref(),
                        );
                    }
                }
                // Your other tabs step back to ink-2, so the one you are on reads first.
                if let (Some(title), Some(_)) = (&row.title, item.tab()) {
                    let ink = if selected { Color::Ink } else { Color::Ink2 };
                    title.setTextColor(Some(&color(ink)));
                }
                if let Some(title) = &row.title
                    && row.emphasis.replace(selected) != selected
                {
                    let weight = if selected {
                        Weight::Medium
                    } else {
                        Weight::Regular
                    };
                    let style = TypeStyle {
                        weight,
                        ..text::BODY
                    };
                    title.setFont(Some(&font(self.mtm, style, Face::Ui)));
                }
            }
        }
        let active = self.browser.active_space_index();
        for (i, dot) in self.ui.dots.iter().enumerate() {
            dot.set_fill(Fill::Dot {
                active: i == active,
            });
        }
        self.update_tile_fills();
    }

    /// Frames of the sidebar, its pages, the brand and the space dots.
    pub(super) fn apply_sidebar_frames(&self, chrome: &ChromeLayout) {
        let ui = &self.ui;
        // Sidebar.
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(chrome.sidebar_radius);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.sidebar_bg.setFrame(ns_rect(local));
        ui.sidebar_bg.set_radius(chrome.sidebar_radius);
        ui.sidebar_bg.set_clips(chrome.sidebar_radius > 0.0);
        ui.sidebar.setFrame(ns_rect(local));
        // The downloads shelf takes its room from the bottom of the tab list.
        let shelf = self.apply_shelf_frames(sb.width, sb.height);
        let pages = Rect::new(
            0.0,
            0.0,
            sb.width,
            (sb.height - BOTTOM_BAR_HEIGHT - shelf).max(0.0),
        );
        ui.pages_clip.setFrame(ns_rect(pages));
        ui.essentials.setFrame(ns_rect(pages));

        let active = self.browser.active_space_index();
        let offset = self.swipe_offset();
        let dragged = self.drag.filter(|d| d.active).map(|d| d.item);
        for (index, space) in self.browser.spaces().iter().enumerate() {
            let Some(page) = ui.pages.get(&space.id()) else {
                continue;
            };
            page.view.setFrame(ns_rect(layout::page_frame(
                index, active, sb.width, sb.height, offset,
            )));
            let layout = layout::layout_space(
                space,
                self.browser.essentials(),
                |t| self.browser.agent_name(t),
                sb.width,
            );
            page.header.setFrame(ns_rect(layout.header));
            self.apply_tray_frames(page, space, &layout, chrome, dragged);
            if index == active {
                self.apply_tile_frames(&layout, dragged);
            }
            for (item, rect) in &layout.items {
                if Some(*item) == dragged || item.is_tile() {
                    continue;
                }
                if let Some(row) = page.rows.get(item) {
                    row.root.setFrame(ns_rect(*rect));
                }
            }
        }

        ui.settings
            .setFrame(ns_rect(layout::settings_button(sb.height)));
        // The gear stays lit while settings show in the page.
        ui.settings.set_fill(Fill::Tool {
            hovered: self.cover_in_page(),
        });
        ui.brand.setFrame(ns_rect(layout::brand_frame(sb.height)));
        ui.new_space
            .setFrame(ns_rect(layout::new_space_button(sb.width, sb.height)));
        // The wordmark gives way to the space dots in a narrow sidebar.
        let dots = layout::space_dots(sb.width, sb.height, ui.dots.len());
        let brand_room = dots.first().map_or(sb.width, |d| d.x) - layout::brand_frame(sb.height).x;
        ui.brand
            .setAlphaValue(if brand_room >= 84.0 { 1.0 } else { 0.0 });
        for (dot, target) in ui.dots.iter().zip(dots) {
            let (cx, cy) = target.center();
            let size = 7.0;
            dot.setFrame(ns_rect(Rect::new(
                cx - size / 2.0,
                cy - size / 2.0,
                size,
                size,
            )));
        }
    }
}
