//! The sidebar pages: creating rows, their text, their fills and their frames.

use super::pinned_marker::{Beside, title_end};
use super::*;
use crate::model::see_through::wants_dark;

/// Views for one space's page in the sidebar.
pub(super) struct PageViews {
    pub(super) view: Retained<Surface>,
    /// Your tabs' list, clipped under the "New tab" row so its rows scroll
    /// there. Its bounds start where its frame does, so rows in it and in
    /// `view` share page coordinates.
    pub(super) list: Retained<Surface>,
    /// The hairline over the agent tabs.
    pub(super) agent_rule: Retained<Surface>,
    /// Carries the active row into the page.
    pub(super) cut: super::cut::CutView,
    /// The blocks behind the rows of splits.
    pub(super) groups: Vec<super::split_group::GroupBlock>,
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
        if self.on_top() {
            // The space button's width shapes the tab row.
            self.update_strip_text();
        }
        let across = self.on_top();
        if self.ui.strip.rows_across.replace(across) != across {
            // Rows are built for their height and shape, which differ between a
            // side and the top. So are the lists' offsets.
            for page in self.ui.pages.values() {
                page.view.removeFromSuperview();
            }
            self.ui.pages.clear();
            self.list_scroll = Default::default();
        }
        let bar = self.bar_if_top();
        let layouts: Vec<_> = self
            .browser
            .spaces()
            .iter()
            .map(|s| self.space_layout(s, width, bar.as_ref()))
            .collect();
        let spaces = self.browser.spaces();

        // Pages.
        self.ui.pages.retain(|id, page| {
            let keep = spaces.iter().any(|s| s.id() == *id);
            if !keep {
                page.view.removeFromSuperview();
            }
            keep
        });
        for (space, layout) in spaces.iter().zip(&layouts) {
            let first = !self.ui.pages.contains_key(&space.id());
            let page = self.ui.pages.entry(space.id()).or_insert_with(|| {
                let view = Surface::new(mtm, Fill::Clear, 0.0);
                // Behind the list, so the active row draws over its start.
                let cut = super::cut::CutView::new(mtm, &view);
                let list = Surface::new(mtm, Fill::Clear, 0.0);
                list.set_clips(true);
                view.addSubview(&list);
                // Behind every row, so rows draw over them.
                let agent_rule = Surface::new(mtm, Fill::Separator, 0.0);
                agent_rule.setHidden(true);
                list.addSubview(&agent_rule);
                self.ui.pages_clip.addSubview(&view);
                PageViews {
                    view,
                    list,
                    agent_rule,
                    cut,
                    groups: Vec::new(),
                    rows: HashMap::new(),
                }
            });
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
                    let row = build_row(mtm, *item, *rect, across);
                    row.root.setFrame(ns_rect(*rect));
                    page.view.addSubview(&row.root);
                    if !first {
                        // The rows under it are still moving out of its way.
                        style::appear(&row.root);
                    }
                    page.rows.insert(*item, row);
                }
                if let Some(row) = page.rows.get(item) {
                    let icon = across && item.tab().is_some() && layout::is_icon_row(rect.width);
                    if row.icon_only.replace(icon) != icon {
                        // Its insides are placed next, for the width it will have.
                        row.root.setFrameSize(NSSize::new(rect.width, rect.height));
                    }
                }
            }
            super::split_group::sync_blocks(mtm, page, layout, first);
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
                let seen = self.seen_through(space, *item);
                let shown_icon = match seen {
                    Some(page) => Self::fitted_icon_on(tab, wants_dark(page)).image,
                    None => self.shown_icon(tab),
                };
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
                self.update_agent_line(tab.agent.as_ref(), row, seen.is_some());
                if let Some(spinner) = &row.spinner {
                    let loading = self.row_spinners.shows(tab.id, tab.nav.loading);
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
        self.update_glass();
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            let is_active_space = space.id() == self.browser.active_space().id();
            let hole = space.active().map(SidebarItem::Tab);
            page.cut
                .set_seen(hole.and_then(|item| self.seen_through(space, item)));
            for (item, row) in &page.rows {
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
                // A dragged tab held over this row: letting go makes a folder.
                let held = self.is_held(*item);
                let hovered = hovered || held;
                let seen = self.seen_through(space, *item);
                Self::dress_row(row, seen);
                row.root.set_fill(match item {
                    // The hairline never fills. Its "Clear" answers the pointer.
                    SidebarItem::Header(_) => Fill::Clear,
                    // What shows through the hole behind the row is its fill.
                    _ if self.in_hole(space, *item) => Fill::Clear,
                    // On a split's block a row's own hover would not show.
                    SidebarItem::Tab(t) if !selected && hovered && page.is_grouped(*t) => {
                        Fill::Wash {
                            hovered: true,
                            pressed: false,
                        }
                    }
                    _ => seen.map_or(Fill::Row { selected, hovered }, Fill::Seen),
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
                // Only a held drop outlines a row. Agent tabs speak through their
                // status line and dot.
                let hold = held.then_some(Outline {
                    color: Color::Ink,
                    width: HAIRLINE,
                });
                let ring = if is_active_space {
                    self.focus_outline(*item, hold)
                } else {
                    hold
                };
                row.root.set_outline(ring);
                if let Some(tab) = item.tab().and_then(|t| self.browser.tab(t)) {
                    self.update_agent_dot(tab.agent.as_ref(), row, hovered);
                }
                let icon_only = row.icon_only.get();
                if let Some(title) = &row.title {
                    title.setHidden(icon_only);
                }
                if let Some(close) = &row.close {
                    let close_hidden = icon_only
                        || if control.is_some() {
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
                    speaker.update(&row.root, tab.audio, tab.agent.is_some(), icon_only);
                    // Tabs are short of room in the strip, so there a title runs
                    // on where no close button or dot shows.
                    let closes = row.close.as_ref().is_some_and(|c| !c.isHidden());
                    let beside = Beside {
                        speaker: tab.audio.shown(),
                        end: !self.on_top() || closes || control.is_some(),
                        icon_only,
                    };
                    let away = tab.left_pinned_page();
                    if let Some(marker) = &row.marker {
                        marker.update(&row.root, away, beside);
                    }
                    let end = title_end(away, beside);
                    row.title_end.set(end);
                    if let Some(title) = &row.title {
                        let mut frame = title.frame();
                        let room = row.root.bounds().size.width - frame.origin.x - end;
                        frame.size.width = room.max(0.0);
                        title.setFrame(frame);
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
        if !self.on_top() {
            self.place_space_name(&self.foot());
        }
        let active = self.browser.active_space_index();
        for (i, dot) in self.ui.dots.iter().enumerate() {
            dot.set_fill(Fill::Dot {
                active: i == active,
            });
        }
        self.update_tile_fills();
    }

    /// Frames of the sidebar, its pages and its foot.
    pub(super) fn apply_sidebar_frames(&self, chrome: &ChromeLayout) {
        if self.on_top() {
            self.apply_strip_frames(chrome);
            return;
        }
        let ui = &self.ui;
        ui.strip.hide();
        ui.settings.setHidden(false);
        ui.agents.setHidden(false);
        ui.agents_dot.setAlphaValue(1.0);
        ui.new_space.setHidden(false);
        ui.bar_tag.setHidden(false);
        ui.space_name.setHidden(false);
        for dot in &ui.dots {
            dot.setHidden(false);
        }
        // Sidebar.
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(chrome.sidebar_radius);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        // The host's own hairline would draw over the tabs. `sidebar_edge` stands
        // in for it, behind them.
        ui.sidebar_host.set_outline(Some(Outline {
            color: Color::Rule,
            width: 0.0,
        }));
        let edge = match self.sidebar.side() {
            SidebarSide::Right => 0.0,
            SidebarSide::Left | SidebarSide::Top => sb.width - HAIRLINE,
        };
        ui.sidebar_edge
            .setFrame(ns_rect(Rect::new(edge, 0.0, HAIRLINE, sb.height)));
        ui.sidebar_edge.setHidden(!chrome.sidebar_floats);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.glass.paper.setFrame(ns_rect(local));
        ui.sidebar_bg.setFrame(ns_rect(local));
        ui.glass.paper.set_radius(chrome.sidebar_radius);
        ui.sidebar_bg.set_radius(chrome.sidebar_radius);
        ui.sidebar_bg.set_clips(chrome.sidebar_radius > 0.0);
        ui.sidebar.setFrame(ns_rect(local));
        self.apply_downloads_card(chrome);
        // The foot's two shelves: the space row, then the tools and panels.
        let foot = self.foot();
        self.apply_panel_bar_frames(&foot);
        // The Closed row ends the tab list, just above the foot.
        let closed = self.apply_closed_row_frames(sb.width, foot.top);
        // Open, the Closed list unfolds up from its row, and the tabs give it room.
        let bottom = (foot.top - closed).max(0.0);
        let unfolded = self.closed_list_height(sb.width, (bottom - SPACE_TOP).max(0.0));
        let pages = Rect::new(0.0, 0.0, sb.width, (bottom - unfolded).max(0.0));
        ui.pages_clip.setFrame(ns_rect(pages));
        ui.essentials.setFrame(ns_rect(pages));
        self.apply_closed_frames(Rect::new(0.0, pages.height, sb.width, unfolded));

        let active = self.browser.active_space_index();
        let offset = self.swipe_offset();
        let dragged = self.drag.filter(|d| d.active).map(|d| d.item);
        for (index, space) in self.browser.spaces().iter().enumerate() {
            let Some(page) = ui.pages.get(&space.id()) else {
                continue;
            };
            page.view.setFrame(ns_rect(layout::page_frame(
                index, active, sb.width, foot.top, offset,
            )));
            let layout = self.space_layout(space, sb.width, None);
            // The list runs from under "New tab" to the bottom of the pages.
            let top = layout.list_top.min(pages.height);
            page.list
                .setFrame(ns_rect(Rect::new(0.0, top, sb.width, pages.height - top)));
            page.list.setBoundsOrigin(NSPoint::new(0.0, top));
            self.apply_agent_frames(page, space, &layout, chrome, dragged);
            if index == active {
                self.apply_tile_frames(&layout, dragged);
                self.apply_list_scroller(&layout, sb.width, pages.height, offset);
            }
            hang_rows(page, &layout, dragged);
            for (item, rect) in &layout.items {
                if Some(*item) == dragged || item.is_tile() {
                    continue;
                }
                if let Some(row) = page.rows.get(item) {
                    row.root.setFrame(ns_rect(*rect));
                }
            }
        }

        ui.settings.setFrame(ns_rect(foot.settings));
        // The gear stays lit while settings show in the page.
        ui.settings.set_fill(Fill::Tool {
            hovered: self.cover_page() == Some(CoverPage::Settings),
        });
        self.place_downloads_button(Some(foot.downloads));
        self.place_agents_button(foot.agents);
        self.place_account_button(foot.account);
        self.place_update_button(foot.update);
        // The agents button stays lit while the agents page shows.
        ui.agents.set_fill(Fill::Tool {
            hovered: self.cover_page() == Some(CoverPage::Agents),
        });
        ui.bar_tag.setFrame(ns_rect(foot.tag));
        ui.bar_tag
            .setAlphaValue(if foot.tag_fits() { 1.0 } else { 0.0 });
        ui.new_space.setFrame(ns_rect(foot.new_space));
        self.place_space_name(&foot);
        for (dot, target) in ui.dots.iter().zip(&foot.dots) {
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

    /// Where everything in the sidebar's foot sits, for its frames and clicks.
    pub(super) fn foot(&self) -> layout::Foot {
        let (width, height) = self.sidebar_size();
        self.foot_for(width, height)
    }

    /// Where the foot sits in a sidebar `width` by `height`, before its frames are set.
    pub(super) fn foot_for(&self, width: f64, height: f64) -> layout::Foot {
        layout::foot(
            width,
            height,
            self.browser.spaces().len(),
            self.panel_count(),
            crate::model::account::on(),
            crate::model::update::ready().is_some(),
        )
    }
}

/// Puts each row of a page where it belongs: your tabs' rows in the list that
/// scrolls, the rest in the page itself.
pub(super) fn hang_rows(
    page: &PageViews,
    layout: &layout::SpaceLayout,
    dragged: Option<SidebarItem>,
) {
    for (n, (item, _)) in layout.items.iter().enumerate() {
        if Some(*item) == dragged {
            continue;
        }
        if let Some(row) = page.rows.get(item) {
            let parent = if n < layout.fixed {
                &page.view
            } else {
                &page.list
            };
            hang(&row.root, parent, false);
        }
    }
}

/// Moves `view` into `parent` unless it is there already. `back` puts it
/// behind its new siblings.
pub(super) fn hang(view: &NSView, parent: &NSView, back: bool) {
    // SAFETY: reading the view hierarchy on the main thread.
    let current = unsafe { view.superview() };
    if current.is_some_and(|s| std::ptr::eq(&*s, parent)) {
        return;
    }
    view.removeFromSuperview();
    if back {
        parent.addSubview_positioned_relativeTo(
            view,
            objc2_app_kit::NSWindowOrderingMode::Below,
            None,
        );
    } else {
        parent.addSubview(view);
    }
}
