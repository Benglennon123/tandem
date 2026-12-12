//! The device view on the stage: a bar over the page with the device, its size,
//! turn and close, the page at that size on a desk, and grips that drag a
//! responsive page's size. See `docs/brand.md`, Device view.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSEvent, NSImageView, NSTextField, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{Inner, later};
use crate::mac::choice_menu::{MenuLine, pop_up_at_pointer};
use crate::mac::cursor::{Cursor, set_cursor};
use crate::mac::style::{label, place_label, set_text, symbol_view, text_width};
use crate::mac::views::{EventView, Fill, Pointer, Source, Surface, ViewEvent};
use crate::model::device_view::{self, DEVICES, DeviceState, Grip, Metrics, RESPONSIVE};
use crate::model::devtools_dock::Frame;
use crate::tokens::{Color, Face, Weight, device_view as tokens, radius, space, text};

/// What a button in the bar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// Pick another device.
    Pick,
    /// Turn the device a quarter.
    Turn,
    /// Close the device view.
    Close,
}

/// A button in the bar: a hit area over a fill that lights under the pointer.
struct Button {
    hit: Retained<EventView>,
    body: Retained<Surface>,
    text: Option<Retained<NSTextField>>,
    icon: Retained<NSImageView>,
}

impl Button {
    fn new(
        mtm: MainThreadMarker,
        bar: &NSView,
        stage: &Weak<Inner>,
        action: Action,
        word: Option<&str>,
        icon: &str,
    ) -> Self {
        let hit = EventView::new(mtm, Source::DevTools, true, false);
        hit.track_pointer();
        let body = Surface::decoration(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
        let text = word.map(|w| label(mtm, w, text::BODY, Face::Ui, Color::Ink));
        let tint = if word.is_some() {
            Color::Ink2
        } else {
            Color::Ink
        };
        let icon = symbol_view(mtm, icon, tokens::ICON, Weight::Regular, tint);
        if let Some(t) = &text {
            body.addSubview(t);
        }
        body.addSubview(&icon);
        hit.addSubview(&body);
        bar.addSubview(&hit);
        let weak = stage.clone();
        let lit = body.retain();
        hit.set_handler(Box::new(move |_, event| {
            let ViewEvent::Pointer { kind, .. } = event else {
                return false;
            };
            match kind {
                Pointer::Moved => lit.set_fill(Fill::Tool { hovered: true }),
                Pointer::Exited => lit.set_fill(Fill::Tool { hovered: false }),
                Pointer::Up => {
                    let weak = weak.clone();
                    later(move || act(&weak, action));
                }
                _ => {}
            }
            true
        }));
        Self {
            hit,
            body,
            text,
            icon,
        }
    }

    /// The width it needs.
    fn width(&self) -> f64 {
        match &self.text {
            Some(t) => space::S8 + text_width(t) + space::S4 + tokens::ICON + space::S8,
            None => tokens::BUTTON,
        }
    }

    /// Puts it at `x` in the bar, centred down it.
    fn place(&self, x: f64, bar_height: f64) -> f64 {
        let width = self.width();
        let h = tokens::BUTTON;
        let y = ((bar_height - h) / 2.0).round();
        self.hit
            .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, h)));
        self.body
            .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, h)));
        let icon_x = match &self.text {
            Some(t) => {
                let w = text_width(t);
                place_label(t, space::S8, w, h);
                space::S8 + w + space::S4
            }
            None => ((width - tokens::ICON) / 2.0).round(),
        };
        let icon_y = ((h - tokens::ICON) / 2.0).round();
        self.icon.setFrame(NSRect::new(
            NSPoint::new(icon_x, icon_y),
            NSSize::new(tokens::ICON, tokens::ICON),
        ));
        width
    }
}

/// A grip on the page's edge, and the handle drawn in it.
struct GripView {
    grip: Grip,
    hit: Retained<EventView>,
    handle: Retained<Surface>,
}

/// The device view on one tab's stage.
pub(super) struct Device {
    desk: Retained<Surface>,
    bar: Retained<Surface>,
    pick: Button,
    size: Retained<NSTextField>,
    scale: Retained<NSTextField>,
    turn: Button,
    close: Button,
    grips: Vec<GripView>,
    state: Cell<DeviceState>,
    /// The scale the page is drawn at now.
    drawn: Cell<f64>,
    /// The state and scale last told to `on_change`.
    told: Cell<Option<(DeviceState, f64)>>,
    /// A drag of a grip: which, where it started in screen points, the size then,
    /// and the scale then.
    drag: Cell<Option<(Grip, NSPoint, DeviceState, f64)>>,
    on_change: Rc<dyn Fn(DeviceState, f64)>,
    on_close: Rc<dyn Fn()>,
}

impl Device {
    pub(super) fn new(
        mtm: MainThreadMarker,
        stage: &Rc<Inner>,
        state: DeviceState,
        on_change: Rc<dyn Fn(DeviceState, f64)>,
        on_close: Rc<dyn Fn()>,
    ) -> Self {
        let weak = stage.me.clone();
        let desk = Surface::decoration(mtm, Fill::Paper, 0.0);
        stage.container.addSubview_positioned_relativeTo(
            &desk,
            NSWindowOrderingMode::Below,
            Some(&stage.page),
        );
        let bar = Surface::new(mtm, Fill::Paper, 0.0);
        stage.container.addSubview(&bar);
        let pick = Button::new(
            mtm,
            &bar,
            &weak,
            Action::Pick,
            Some(state.name()),
            "chevron.down",
        );
        let size = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        let scale = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
        bar.addSubview(&size);
        bar.addSubview(&scale);
        let turn = Button::new(mtm, &bar, &weak, Action::Turn, None, "rotate.right");
        let close = Button::new(mtm, &bar, &weak, Action::Close, None, "xmark");
        let grips = [Grip::Right, Grip::Bottom, Grip::Corner]
            .into_iter()
            .map(|grip| {
                let hit = EventView::new(mtm, Source::DevTools, true, false);
                hit.track_pointer();
                let handle = Surface::decoration(mtm, Fill::Separator, radius::CONTROL);
                hit.addSubview(&handle);
                stage.container.addSubview(&hit);
                let weak = weak.clone();
                hit.set_handler(Box::new(move |_, event| grip_event(&weak, grip, event)));
                GripView { grip, hit, handle }
            })
            .collect();
        Self {
            desk,
            bar,
            pick,
            size,
            scale,
            turn,
            close,
            grips,
            state: Cell::new(state),
            drawn: Cell::new(1.0),
            told: Cell::new(None),
            drag: Cell::new(None),
            on_change,
            on_close,
        }
    }

    pub(super) fn state(&self) -> DeviceState {
        self.state.get()
    }

    /// Lays out the bar, the desk, the grips and the page in `region`. Returns
    /// where the page goes.
    pub(super) fn lay_out(&self, stage: &Inner, region: Frame) -> Frame {
        let state = self.state.get();
        let metrics = Metrics {
            bar: tokens::BAR,
            margin: tokens::MARGIN,
            grip: tokens::GRIP,
        };
        let layout = device_view::layout(region, &state, metrics);
        self.desk.setFrame(stage.rect(layout.area));
        self.bar.setFrame(stage.rect(layout.bar));
        self.lay_out_bar(&state, layout.scale, layout.bar);
        for g in &self.grips {
            let frame = layout.grips.and_then(|all| {
                all.iter()
                    .find(|(grip, _)| *grip == g.grip)
                    .map(|(_, f)| *f)
            });
            g.hit.setHidden(frame.is_none());
            if let Some(f) = frame {
                g.hit.setFrame(stage.rect(f));
                g.handle.setFrame(handle_rect(g.grip, f));
            }
        }
        for view in [&**self.desk, &**self.bar] {
            view.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        }
        self.drawn.set(layout.scale);
        self.tell(state, layout.scale);
        layout.page
    }

    /// Takes the device view off the stage.
    pub(super) fn remove(self) {
        self.desk.removeFromSuperview();
        self.bar.removeFromSuperview();
        for g in &self.grips {
            g.hit.removeFromSuperview();
        }
    }

    /// Centres the device's name, size, scale and turn in the bar, with close at
    /// its right end.
    fn lay_out_bar(&self, state: &DeviceState, scale: f64, bar: Frame) {
        if let Some(t) = &self.pick.text {
            set_text(t, state.name());
        }
        set_text(&self.size, &state.size_label());
        let percent = (scale * 100.0).round();
        let shrunk = percent < 100.0;
        set_text(
            &self.scale,
            &if shrunk {
                format!("{percent}%")
            } else {
                String::new()
            },
        );
        self.scale.setHidden(!shrunk);
        let gap = space::S8;
        let size_w = text_width(&self.size);
        let scale_w = if shrunk { text_width(&self.scale) } else { 0.0 };
        let group = self.pick.width()
            + gap
            + size_w
            + if shrunk { gap + scale_w } else { 0.0 }
            + gap
            + self.turn.width();
        let mut x = ((bar.width - group) / 2.0).round().max(space::S8);
        x += self.pick.place(x, bar.height) + gap;
        place_label(&self.size, x, size_w, bar.height);
        x += size_w + gap;
        if shrunk {
            place_label(&self.scale, x, scale_w, bar.height);
            x += scale_w + gap;
        }
        self.turn.place(x, bar.height);
        self.close
            .place(bar.width - space::S8 - tokens::BUTTON, bar.height);
    }

    /// Tells the owner the state and scale, once each time they change, after the
    /// layout in hand is done.
    fn tell(&self, state: DeviceState, scale: f64) {
        if self.told.get() == Some((state, scale)) {
            return;
        }
        self.told.set(Some((state, scale)));
        let on_change = Rc::clone(&self.on_change);
        later(move || on_change(state, scale));
    }
}

/// The handle's place inside a grip of `frame`, in the grip's own flipped view.
fn handle_rect(grip: Grip, frame: Frame) -> NSRect {
    let (thin, long) = tokens::HANDLE;
    let (w, h) = match grip {
        Grip::Right => (thin, long.min(frame.height)),
        Grip::Bottom => (long.min(frame.width), thin),
        Grip::Corner => (thin, thin),
    };
    NSRect::new(
        NSPoint::new(
            ((frame.width - w) / 2.0).round(),
            ((frame.height - h) / 2.0).round(),
        ),
        NSSize::new(w, h),
    )
}

/// Runs a bar button's action. Called on the turn after the click.
fn act(stage: &Weak<Inner>, action: Action) {
    let Some(stage) = stage.upgrade() else { return };
    let Some(state) = stage.device.borrow().as_ref().map(Device::state) else {
        return;
    };
    let next = match action {
        Action::Close => {
            let close = stage
                .device
                .borrow()
                .as_ref()
                .map(|d| Rc::clone(&d.on_close));
            if let Some(close) = close {
                close();
            }
            return;
        }
        Action::Turn => state.turned(),
        Action::Pick => match pick(&state) {
            Some(next) => next,
            None => return,
        },
    };
    if let Some(d) = stage.device.borrow().as_ref() {
        d.state.set(next);
    }
    stage.lay_out();
}

/// Shows the devices at the pointer. Returns the one picked, if any.
fn pick(state: &DeviceState) -> Option<DeviceState> {
    let mut lines = vec![
        MenuLine::Choice {
            title: RESPONSIVE.to_owned(),
            checked: state.is_responsive(),
            enabled: true,
        },
        MenuLine::Separator,
    ];
    lines.extend(DEVICES.iter().enumerate().map(|(i, d)| MenuLine::Choice {
        title: d.name.to_owned(),
        checked: state.device == Some(i),
        enabled: true,
    }));
    match pop_up_at_pointer(&lines)? {
        0 => Some(DeviceState::responsive(state.width, state.height)),
        n => Some(DeviceState::device(n.checked_sub(2)?)),
    }
}

/// Drags a grip on the page's edge, and shows the resize pointer over it.
fn grip_event(stage: &Weak<Inner>, grip: Grip, event: ViewEvent) -> bool {
    let Some(stage) = stage.upgrade() else {
        return false;
    };
    let ViewEvent::Pointer { kind, .. } = event else {
        return false;
    };
    let cursor = if grip == Grip::Bottom {
        Cursor::ResizeUpDown
    } else {
        Cursor::Resize
    };
    let at = NSEvent::mouseLocation();
    let relayout = {
        let device = stage.device.borrow();
        let Some(d) = device.as_ref() else {
            return false;
        };
        let handle = d.grips.iter().find(|g| g.grip == grip).map(|g| &g.handle);
        match kind {
            Pointer::Moved => {
                set_cursor(cursor);
                if let Some(h) = handle {
                    h.set_fill(Fill::Tool { hovered: true });
                }
                false
            }
            Pointer::Exited => {
                if d.drag.get().is_none() {
                    set_cursor(Cursor::Arrow);
                }
                if let Some(h) = handle {
                    h.set_fill(Fill::Separator);
                }
                false
            }
            Pointer::Down => {
                d.drag.set(Some((grip, at, d.state.get(), d.drawn.get())));
                false
            }
            Pointer::Dragged => {
                if let Some((grip, start, from, scale)) = d.drag.get() {
                    let next =
                        device_view::dragged(from, grip, at.x - start.x, at.y - start.y, scale);
                    d.state.set(next);
                    set_cursor(cursor);
                }
                true
            }
            Pointer::Up => {
                d.drag.set(None);
                false
            }
            Pointer::Secondary | Pointer::Middle => return false,
        }
    };
    if relayout {
        stage.lay_out();
    }
    true
}
