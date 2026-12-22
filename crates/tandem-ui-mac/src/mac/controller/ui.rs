//! The window and the views every part of the chrome shares.

use super::*;

/// Every view the chrome owns.
pub(super) struct Ui {
    pub(super) window: Retained<NSWindow>,
    pub(super) root: Retained<EventView>,
    pub(super) backdrop: Retained<Surface>,
    pub(super) card: Retained<Surface>,
    pub(super) clip: Retained<Surface>,
    /// Rounds the page's corners from above, in the backdrop's color.
    pub(super) corners: Retained<Surface>,
    pub(super) empty: Retained<NSTextField>,
    /// The line under a private window's empty state. None in a normal window.
    pub(super) empty_note: Option<Retained<NSTextField>>,
    pub(super) sidebar_host: Retained<Surface>,
    /// The sidebar's paper, and the glass in its active tab.
    pub(super) glass: super::glass::Glass,
    /// Holds everything on the paper. Paints nothing itself.
    pub(super) sidebar_bg: Retained<Surface>,
    /// The hairline down a floating sidebar's edge in Ink, behind the tabs.
    pub(super) sidebar_edge: Retained<Surface>,
    /// Holds the Downloads list under the tab strip, where the strip has no room for it.
    pub(super) downloads_card: Retained<Surface>,
    /// The tab strip's own buttons: space, downloads and settings.
    pub(super) strip: strip::StripViews,
    pub(super) sidebar: Retained<EventView>,
    pub(super) pages_clip: Retained<Surface>,
    /// Holds the Essentials tiles above the pages, so they stay put while spaces slide.
    pub(super) essentials: Retained<Surface>,
    /// The scroll bar beside your tabs while they overflow.
    pub(super) list_scroller: Retained<Surface>,
    /// The hairline under "New tab" while your tabs are scrolled.
    pub(super) list_edge: Retained<Surface>,
    pub(super) tiles: HashMap<TabId, super::essentials::TileViews>,
    /// The empty slots that complete the grid's shape, under the tiles.
    pub(super) slots: Vec<Retained<Surface>>,
    /// The ink line that shows where a dragged tab will land.
    pub(super) drop_line: Retained<Surface>,
    pub(super) pages: HashMap<SpaceId, PageViews>,
    pub(super) tools: Vec<(ToolbarButton, ToolViews)>,
    pub(super) address: AddressViews,
    /// Holds "Alpha" after the downloads button, or "Private" in a private window.
    pub(super) bar_tag: Retained<Surface>,
    /// The name of the space you are in, just before the space dots.
    pub(super) space_name: Retained<NSTextField>,
    /// The "+" at the right of the space row that makes a new space.
    pub(super) new_space: Retained<Surface>,
    /// The gear at the left of the tool shelf that opens settings.
    pub(super) settings: Retained<Surface>,
    /// The brain after downloads that opens the agents page.
    pub(super) agents: Retained<Surface>,
    /// The still `needs-you` dot on the agents button.
    pub(super) agents_dot: Retained<Surface>,
    /// The account button alone at the shelf's right end, while the account is on.
    pub(super) account: super::account_button::AccountViews,
    /// The restart to update button before the account, once an update is ready.
    pub(super) update: super::update_button::UpdateViews,
    pub(super) pill: PillViews,
    /// What the agent did in the active tab, under the pill.
    pub(super) trail: super::trail::TrailViews,
    /// The approval ask in the panel's steps, and the card over the page.
    pub(super) approval: super::approval::ApprovalViews,
    /// The replay card over the page.
    pub(super) replay: super::replay::ReplayViews,
    pub(super) dots: Vec<Retained<Surface>>,
    pub(super) command: CommandViews,
    pub(super) mounted: Option<(TabId, Retained<NSView>)>,
    /// The second page, rule and outlines of split view.
    pub(super) split: super::split::SplitViews,
}

pub(super) fn fill_mask() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

/// How a button in the sidebar's foot looks. Yours, so in ink.
#[derive(Clone, Copy)]
enum BarButton {
    /// The "+" on the space row: a small `ink-2` symbol on a dot-sized target.
    Quiet,
    /// A tool on the shelf: a toolbar button, as at the top of the sidebar.
    Tool,
}

fn build_bar_button(
    mtm: MainThreadMarker,
    parent: &NSView,
    symbol: &str,
    tip: &str,
    look: BarButton,
) -> Retained<Surface> {
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let (size, point) = match look {
        BarButton::Quiet => (layout::DOT_TARGET, ICON_TINY + 2.0),
        BarButton::Tool => (layout::TOOL_SIZE, text::BODY.size),
    };
    let color = Color::Ink2;
    let icon = symbol_view(mtm, symbol, point, Weight::Medium, color);
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, size, size)));
    button.addSubview(&icon);
    button.setToolTip(Some(&NSString::from_str(tip)));
    parent.addSubview(&button);
    button
}

/// The slot after the downloads button on the tool shelf. It says "Alpha",
/// and a private window puts "Private" in its place.
fn build_bar_tag(mtm: MainThreadMarker, parent: &NSView) -> Retained<Surface> {
    let tag = Surface::new(mtm, Fill::Clear, 0.0);
    super::alpha_tag::build(mtm, &tag);
    parent.addSubview(&tag);
    tag
}

pub(super) fn build_ui(mtm: MainThreadMarker, controller: &ChromeController) -> Ui {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1280.0, 820.0));
    let window = crate::mac::views::BrowserWindow::create(mtm, frame, style);
    // SAFETY: we keep our own strong reference, so AppKit must not release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("tandem"));
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    // An empty compact toolbar insets the traffic lights from the window corner,
    // so they sit inside the peeking sidebar and keep their place on resize.
    let toolbar = NSToolbar::new(mtm);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    window.setMinSize(NSSize::new(640.0, 420.0));
    window.setBackgroundColor(Some(&color(Color::Paper)));
    window.setDelegate(Some(ProtocolObject::from_ref(controller)));

    let root = EventView::new(mtm, Source::Root, false, true);
    root.set_handler(handler(controller));
    root.track_pointer();

    // Paper, not glass: the window is flat warm paper, with no vibrancy.
    let backdrop = Surface::new(mtm, Fill::Paper, 0.0);
    root.addSubview(&backdrop);

    let card = Surface::new(mtm, Fill::Page, layout::CONTENT_RADIUS);
    root.addSubview(&card);
    // A plain rectangle clip. Rounding it would make Core Animation draw the page
    // off screen every frame. `corners` rounds it instead. See `layout::corners`.
    let clip = Surface::new(mtm, Fill::Page, 0.0);
    clip.set_clips(true);
    clip.setAutoresizingMask(fill_mask());
    card.addSubview(&clip);
    let empty = label(
        mtm,
        "No tabs yet. Press \u{2318}T to open one.",
        text::BODY,
        Face::Ui,
        Color::Ink3,
    );
    center_text(&empty);
    empty.setFrame(NSRect::new(
        NSPoint::new(0.0, 300.0),
        NSSize::new(800.0, 20.0),
    ));
    empty.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    clip.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(800.0, 620.0),
    ));
    clip.addSubview(&empty);
    let split = super::split::build_split(mtm, &clip);
    let corners = Surface::decoration(mtm, Fill::Clear, 0.0);
    corners.set_outline(Some(Outline {
        color: Color::Paper,
        width: layout::CORNER_BAND,
    }));
    card.addSubview(&corners);

    let sidebar_host = Surface::new(mtm, Fill::Clear, 0.0);
    root.addSubview(&sidebar_host);
    let glass = super::glass::Glass::new(mtm, &sidebar_host);
    // In the paper, so a hole in it breaks the hairline too.
    let sidebar_edge = Surface::decoration(mtm, Fill::FloatEdge, 0.0);
    sidebar_edge.setHidden(true);
    glass.paper.addSubview(&sidebar_edge);
    let sidebar_bg = Surface::new(mtm, Fill::Clear, 0.0);
    sidebar_host.addSubview(&sidebar_bg);
    let sidebar = EventView::new(mtm, Source::Sidebar, true, false);
    sidebar.set_handler(handler(controller));
    sidebar.track_pointer();
    sidebar_bg.addSubview(&sidebar);
    let pages_clip = Surface::new(mtm, Fill::Clear, 0.0);
    pages_clip.set_clips(true);
    sidebar.addSubview(&pages_clip);
    let essentials = Surface::new(mtm, Fill::Clear, 0.0);
    essentials.set_clips(true);
    sidebar.addSubview(&essentials);
    let list_edge = Surface::new(mtm, Fill::Separator, 0.0);
    list_edge.setHidden(true);
    sidebar.addSubview(&list_edge);
    let list_scroller = Surface::new(
        mtm,
        Fill::Status(Color::Ink3),
        layout::LIST_SCROLLER_WIDTH / 2.0,
    );
    list_scroller.setHidden(true);
    sidebar.addSubview(&list_scroller);
    // Above the pages, hidden until a drag. Ink, because the drag is yours.
    let drop_line = Surface::new(mtm, Fill::Status(Color::Ink), layout::DROP_LINE / 2.0);
    drop_line.setHidden(true);
    sidebar.addSubview(&drop_line);
    let tools = build_tools(mtm, &sidebar);
    let address = build_address(mtm, &sidebar);
    let bar_tag = build_bar_tag(mtm, &sidebar);
    let space_name = super::space_name::build(mtm, &sidebar);
    let new_space = build_bar_button(mtm, &sidebar, "plus", "New space", BarButton::Quiet);
    let settings = build_bar_button(
        mtm,
        &sidebar,
        "gearshape",
        "Settings  \u{2318},",
        BarButton::Tool,
    );
    let agents = build_bar_button(
        mtm,
        &sidebar,
        "brain",
        super::agents_button::agents_tip(),
        BarButton::Tool,
    );
    let agents_dot = super::agents_button::build_needs_you_dot(mtm, &sidebar);
    let account = super::account_button::build(mtm, &sidebar);
    let update = super::update_button::build(mtm, &sidebar);
    let strip = strip::build_strip(mtm, &sidebar);

    // Floats over the page, so it casts the one shadow.
    let downloads_card = Surface::new(mtm, Fill::Sheet, radius::SHEET);
    downloads_card.set_shadow(true);
    downloads_card.setHidden(true);
    root.addSubview(&downloads_card);

    // The replay lays the page back under the pill, so the pill stays in reach.
    let replay = super::replay::build_replay(mtm, controller, &root);
    let pill = build_pill(mtm, controller, &root);
    let trail = super::trail::build_trail(mtm, controller, &root);
    let approval = super::approval::build_approval(mtm, controller, &trail.host);
    let command = build_command(mtm, controller, &root);

    window.setContentView(Some(&root));
    window.center();

    Ui {
        window,
        root,
        backdrop,
        card,
        clip,
        corners,
        empty,
        empty_note: None,
        sidebar_host,
        glass,
        sidebar_bg,
        sidebar_edge,
        downloads_card,
        strip,
        sidebar,
        pages_clip,
        list_scroller,
        list_edge,
        essentials,
        tiles: HashMap::new(),
        slots: Vec::new(),
        drop_line,
        pages: HashMap::new(),
        tools,
        address,
        bar_tag,
        space_name,
        new_space,
        settings,
        agents,
        agents_dot,
        account,
        update,
        pill,
        trail,
        approval,
        replay,
        dots: Vec::new(),
        command,
        mounted: None,
        split,
    }
}
