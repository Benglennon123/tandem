//! The page's right click menu, shown as a native `NSMenu`. macOS only.
//!
//! CEF asks [`ContextMenuHandler::run_context_menu`] to show the menu. We read
//! the click into a [`MenuContext`], lay it out with [`menu_items`], pop up an
//! `NSMenu` at the pointer and run the chosen action ourselves. CEF's own menu
//! model is ignored. An agent's right click gets no native menu: see
//! [`show_native_menu`].

use std::cell::Cell;

use cef::*;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventType, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypePNG,
    NSPasteboardTypeString,
};
use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSProcessInfo, NSString};

use crate::embed::{PageEvent, PageEvents};
use crate::file_name;
use crate::menu_items::{MenuAction, MenuContext, MenuEntry, menu_items, show_native_menu};
use crate::prompts::OwnerSlot;
use crate::tools::{PageTools, choose_save_path};

// CEF's context menu flags. The cef-rs newtypes expose only the raw bits.
const TYPE_LINK: u32 = 4;
const TYPE_SELECTION: u32 = 16;
const TYPE_EDITABLE: u32 = 32;
const EDIT_CAN_CUT: u32 = 4;
const EDIT_CAN_COPY: u32 = 8;
const EDIT_CAN_PASTE: u32 = 16;

/// Builds the context menu handler for an embedded browser.
pub(crate) fn handler(events: PageEvents, owner: OwnerSlot) -> ContextMenuHandler {
    EmbedContextMenu::new(events, owner)
}

/// How long ago AppKit dispatched the event it is handling, if it is a mouse event.
fn mouse_event_age() -> Option<f64> {
    let mtm = MainThreadMarker::new()?;
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    let mouse = matches!(
        event.r#type(),
        NSEventType::LeftMouseDown
            | NSEventType::LeftMouseUp
            | NSEventType::RightMouseDown
            | NSEventType::RightMouseUp
            | NSEventType::OtherMouseDown
            | NSEventType::OtherMouseUp
    );
    mouse.then(|| NSProcessInfo::processInfo().systemUptime() - event.timestamp())
}

/// A string from CEF, or `None` when empty.
fn non_empty(s: &CefStringUserfree) -> Option<String> {
    let s = CefString::from(s).to_string();
    (!s.is_empty()).then_some(s)
}

/// Reads what was under the pointer. `main` is whether it was in the main frame.
fn context_of(browser: &Browser, params: &ContextMenuParams, main: bool) -> MenuContext {
    let types = params.type_flags().as_ref().0;
    let edit = params.edit_state_flags().as_ref().0;
    let image =
        params.media_type() == ContextMenuMediaType::IMAGE && params.has_image_contents() != 0;
    let mut suggestions = CefStringList::new();
    params.dictionary_suggestions(Some(&mut suggestions));
    MenuContext {
        misspelled: non_empty(&params.misspelled_word()),
        suggestions: suggestions.into_iter().collect(),
        link: (types & TYPE_LINK != 0)
            .then(|| non_empty(&params.link_url()))
            .flatten(),
        image: image.then(|| non_empty(&params.source_url())).flatten(),
        video: main && params.media_type() == ContextMenuMediaType::VIDEO,
        selection: (types & TYPE_SELECTION != 0)
            .then(|| non_empty(&params.selection_text()))
            .flatten(),
        editable: types & TYPE_EDITABLE != 0,
        can_cut: edit & EDIT_CAN_CUT != 0,
        can_copy: edit & EDIT_CAN_COPY != 0,
        can_paste: edit & EDIT_CAN_PASTE != 0,
        can_go_back: browser.can_go_back() != 0,
        can_go_forward: browser.can_go_forward() != 0,
        tailors: crate::tailors::enabled(),
    }
}

wrap_context_menu_handler! {
    struct EmbedContextMenu {
        events: PageEvents,
        owner: OwnerSlot,
    }

    impl ContextMenuHandler {
        fn run_context_menu(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            _model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> i32 {
            let (Some(browser), Some(params), Some(callback)) = (browser, params, callback) else {
                return 0;
            };
            let agent_page = crate::prompts::owner_of(&self.owner).is_some();
            if !show_native_menu(agent_page, mouse_event_age()) {
                // The page already had its `contextmenu` event.
                callback.cancel();
                return 1;
            }
            let main = frame.as_deref().is_some_and(|f| f.is_main() != 0);
            let ctx = context_of(browser, params, main);
            let point = (params.xcoord(), params.ycoord());
            let entries = menu_items(&ctx);
            let picked = pop_up(&entries);
            // We run the action ourselves, so CEF has nothing left to do.
            callback.cancel();
            if let Some(action) = picked {
                tracing::debug!(?action, "context menu");
                run(action, browser, frame.map(|f| f.clone()), &ctx, point, &self.events);
            }
            1
        }
    }
}

/// Carries out a chosen action.
fn run(
    action: MenuAction,
    browser: &Browser,
    frame: Option<Frame>,
    ctx: &MenuContext,
    (x, y): (i32, i32),
    events: &PageEvents,
) {
    let frame = frame.or_else(|| browser.focused_frame());
    match action {
        MenuAction::ReplaceSpelling(i) => {
            if let (Some(host), Some(word)) = (browser.host(), ctx.suggestions.get(i)) {
                host.replace_misspelling(Some(&CefString::from(word.as_str())));
            }
        }
        MenuAction::AddToDictionary => {
            if let (Some(host), Some(word)) = (browser.host(), &ctx.misspelled) {
                host.add_word_to_dictionary(Some(&CefString::from(word.as_str())));
            }
        }
        MenuAction::OpenLinkInNewTab => {
            if let Some(link) = ctx.link.clone() {
                events(PageEvent::OpenTab(link));
            }
        }
        MenuAction::CopyLink => {
            if let Some(link) = &ctx.link {
                copy_string(link);
            }
        }
        MenuAction::SaveImage | MenuAction::CopyImage => {
            if let Some(url) = &ctx.image {
                fetch_image(browser, url, action == MenuAction::SaveImage);
            }
        }
        MenuAction::PictureInPicture => {
            if let Some(main) = browser.main_frame() {
                let script = crate::pip::ask_script(x, y);
                main.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
            }
        }
        MenuAction::SearchSelection => {
            if let Some(text) = ctx.selection.clone() {
                events(PageEvent::Search(text.trim().to_owned()));
            }
        }
        MenuAction::Cut => {
            if let Some(f) = frame {
                f.cut();
            }
        }
        MenuAction::Copy => {
            if let Some(f) = frame {
                f.copy();
            }
        }
        MenuAction::Paste => {
            if let Some(f) = frame {
                f.paste();
            }
        }
        MenuAction::Back => browser.go_back(),
        MenuAction::Forward => browser.go_forward(),
        MenuAction::Reload => browser.reload(),
        MenuAction::InspectElement => PageTools::new(browser.clone()).inspect_element(x, y),
        MenuAction::Tailors => events(PageEvent::TailorsMenu),
    }
}

/// Puts text on the general pasteboard.
fn copy_string(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: reading an immutable framework constant.
    let kind = unsafe { NSPasteboardTypeString };
    board.setString_forType(&NSString::from_str(text), kind);
}

/// Downloads the image, then saves it to a file or copies it.
fn fetch_image(browser: &Browser, url: &str, save: bool) {
    let Some(host) = browser.host() else {
        return;
    };
    let mut callback = ImageDone::new(url.to_owned(), save);
    // Not a favicon, no size limit, cache allowed.
    host.download_image(Some(&CefString::from(url)), 0, 0, 0, Some(&mut callback));
}

wrap_download_image_callback! {
    struct ImageDone {
        url: String,
        save: bool,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: i32,
            image: Option<&mut Image>,
        ) {
            let Some(png) = image.and_then(|i| png_bytes(i)) else {
                tracing::warn!(url = %self.url, status = http_status_code, "image download failed");
                return;
            };
            if self.save {
                let Some(path) = choose_save_path(&file_name::image_name(&self.url)) else {
                    return;
                };
                if let Err(err) = std::fs::write(&path, &png) {
                    tracing::warn!(path = %path.display(), %err, "could not save image");
                }
            } else {
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                // SAFETY: reading an immutable framework constant.
                let kind = unsafe { NSPasteboardTypePNG };
                board.setData_forType(Some(&NSData::with_bytes(&png)), kind);
            }
        }
    }
}

/// Encodes the image as PNG at its natural size.
fn png_bytes(image: &Image) -> Option<Vec<u8>> {
    if image.is_empty() != 0 {
        return None;
    }
    let (mut width, mut height) = (0, 0);
    let data = image.as_png(1.0, 1, Some(&mut width), Some(&mut height))?;
    let mut bytes = vec![0u8; data.size()];
    let read = data.data(Some(&mut bytes), 0);
    bytes.truncate(read);
    (!bytes.is_empty()).then_some(bytes)
}

/// Instance variables of [`MenuPicker`].
struct PickerIvars {
    picked: Cell<Option<isize>>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. `pick:` takes one object argument,
    // as menu actions do, and the ivar is a plain Cell used on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemContextMenuPicker"]
    #[ivars = PickerIvars]
    struct MenuPicker;

    impl MenuPicker {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: Option<&NSMenuItem>) {
            self.ivars().picked.set(sender.map(NSMenuItem::tag));
        }
    }

    unsafe impl NSObjectProtocol for MenuPicker {}
);

impl MenuPicker {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PickerIvars {
            picked: Cell::new(None),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Shows the menu at the pointer and waits. Returns the chosen action.
fn pop_up(entries: &[MenuEntry]) -> Option<MenuAction> {
    let mtm = MainThreadMarker::new()?;
    let picker = MenuPicker::new(mtm);
    let target: &AnyObject = &picker;
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    menu.setAutoenablesItems(false);
    let mut actions = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            MenuEntry::Item {
                action,
                title,
                enabled,
            } => {
                // SAFETY: `pick:` is the picker's own one-argument action.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(sel!(pick:)),
                        &NSString::from_str(""),
                    )
                };
                item.setTag(isize::try_from(actions.len()).ok()?);
                item.setEnabled(*enabled);
                // SAFETY: the picker outlives the menu, which only runs below.
                unsafe { item.setTarget(Some(target)) };
                menu.addItem(&item);
                actions.push(*action);
            }
        }
    }
    // Screen coordinates, so no view is needed. Blocks until the menu closes.
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    let picked = picker.ivars().picked.get()?;
    actions.get(usize::try_from(picked).ok()?).copied()
}
