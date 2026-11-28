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
    pub(super) sidebar_host: Retained<Surface>,
    pub(super) sidebar_bg: Retained<Surface>,
    /// Holds the downloads shelf under the tab strip, where the strip has no room for it.
    pub(super) shelf_card: Retained<Surface>,
    /// The tab strip's own buttons: space, downloads and settings.
    pub(super) strip: strip::StripViews,
    pub(super) sidebar: Retained<EventView>,
    pub(super) pages_clip: Retained<Surface>,
    /// Holds the Essentials tiles above the pages, so they stay put while spaces slide.
    pub(super) essentials: Retained<Surface>,
    pub(super) tiles: HashMap<TabId, super::essentials::TileViews>,
    /// The ink line that shows where a dragged tab will land.
    pub(super) drop_line: Retained<Surface>,
    pub(super) pages: HashMap<SpaceId, PageViews>,
    pub(super) tools: Vec<(ToolbarButton, ToolViews)>,
    pub(super) address: AddressViews,
    pub(super) brand: Retained<Surface>,
    /// The "+" at the right of the bottom bar that makes a new space.
    pub(super) new_space: Retained<Surface>,
    /// The gear at the left of the bottom bar that opens settings.
    pub(super) settings: Retained<Surface>,
    pub(super) pill: PillViews,
    pub(super) dots: Vec<Retained<Surface>>,
    pub(super) command: CommandViews,
    pub(super) mounted: Option<(TabId, Retained<NSView>)>,
    /// The second page, rule and outlines of split view.
    pub(super) split: super::split::SplitViews,
}

pub(super) fn fill_mask() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

/// A small icon button in the sidebar's bottom bar. Yours, so in ink.
fn build_bar_button(
    mtm: MainThreadMarker,
    parent: &NSView,
    symbol: &str,
    tip: &str,
) -> Retained<Surface> {
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let size = layout::DOT_TARGET;
    let icon = symbol_view(mtm, symbol, ICON_TINY + 2.0, Weight::Medium, Color::Ink2);
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, size, size)));
    button.addSubview(&icon);
    button.setToolTip(Some(&NSString::from_str(tip)));
    parent.addSubview(&button);
    button
}

/// The tandem brand: two overlapping circles, one solid and one open, then the wordmark.
pub(super) fn build_brand(mtm: MainThreadMarker, parent: &NSView) -> Retained<Surface> {
    let brand = Surface::new(mtm, Fill::Clear, 0.0);
    // The mark is drawn in ink, never the accent: you solid, your agent open.
    let size = space::S12;
    let y = space::S4;
    let ring = Surface::new(mtm, Fill::Mark { solid: false }, size / 2.0);
    ring.setFrame(ns_rect(Rect::new(space::S8, y, size, size)));
    let dot = Surface::new(mtm, Fill::Mark { solid: true }, size / 2.0);
    dot.setFrame(ns_rect(Rect::new(0.0, y, size, size)));
    brand.addSubview(&ring);
    brand.addSubview(&dot);
    let style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let word = label(mtm, "tandem", style, Face::Ui, Color::Ink);
    // Clear space of at least half the mark's height between mark and wordmark.
    let word_x = space::S8 + size + space::S8;
    place_label(&word, word_x, 64.0, 20.0);
    brand.addSubview(&word);
    brand.setToolTip(Some(&NSString::from_str("tandem")));
    parent.addSubview(&brand);
    brand
}

pub(super) fn build_ui(mtm: MainThreadMarker, controller: &ChromeController) -> Ui {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1280.0, 820.0));
    // SAFETY: standard window initializer with valid arguments.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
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
    let sidebar_bg = Surface::new(mtm, Fill::Paper, 0.0);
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
    // Above the pages, hidden until a drag. Ink, because the drag is yours.
    let drop_line = Surface::new(mtm, Fill::Status(Color::Ink), layout::DROP_LINE / 2.0);
    drop_line.setHidden(true);
    sidebar.addSubview(&drop_line);
    let tools = build_tools(mtm, &sidebar);
    let address = build_address(mtm, &sidebar);
    let brand = build_brand(mtm, &sidebar);
    let new_space = build_bar_button(mtm, &sidebar, "plus", "New space");
    let settings = build_bar_button(mtm, &sidebar, "gearshape", "Settings  \u{2318},");
    let strip = strip::build_strip(mtm, &sidebar);

    // Floats over the page, so it casts the one shadow.
    let shelf_card = Surface::new(mtm, Fill::Paper, radius::SHEET);
    shelf_card.set_shadow(true);
    shelf_card.setHidden(true);
    root.addSubview(&shelf_card);

    let pill = build_pill(mtm, controller, &root);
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
        sidebar_host,
        sidebar_bg,
        shelf_card,
        strip,
        sidebar,
        pages_clip,
        essentials,
        tiles: HashMap::new(),
        drop_line,
        pages: HashMap::new(),
        tools,
        address,
        brand,
        new_space,
        settings,
        pill,
        dots: Vec::new(),
        command,
        mounted: None,
        split,
    }
}
