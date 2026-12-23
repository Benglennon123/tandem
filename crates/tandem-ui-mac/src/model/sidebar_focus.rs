//! Keyboard focus in the sidebar: which item the ring is on, and what each key
//! does there. F6 brings the keys in and takes them back to the page.
//!
//! The keys follow "Keyboard and VoiceOver" in `docs/brand.md`.

use super::layout::SidebarItem;

/// macOS virtual key codes the sidebar answers.
mod code {
    pub(super) const RETURN: u16 = 36;
    pub(super) const TAB: u16 = 48;
    pub(super) const SPACE: u16 = 49;
    pub(super) const DELETE: u16 = 51;
    pub(super) const ESCAPE: u16 = 53;
    pub(super) const ENTER: u16 = 76;
    pub(super) const F6: u16 = 97;
    pub(super) const F10: u16 = 109;
    pub(super) const HOME: u16 = 115;
    pub(super) const FORWARD_DELETE: u16 = 117;
    pub(super) const END: u16 = 119;
    pub(super) const LEFT: u16 = 123;
    pub(super) const RIGHT: u16 = 124;
    pub(super) const DOWN: u16 = 125;
    pub(super) const UP: u16 = 126;
}

/// Modifier keys held with a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Held {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub control: bool,
    /// Option.
    pub option: bool,
    /// Command.
    pub command: bool,
}

/// What a key does while the sidebar has the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusKey {
    /// Move the ring up one item.
    Up,
    /// Move the ring down one item.
    Down,
    /// Move the ring to the first item.
    First,
    /// Move the ring to the last item.
    Last,
    /// Press the item: show the tab, fold the folder, open a new tab.
    Open,
    /// Close the tab under the ring.
    Close,
    /// Open the item's menu.
    Menu,
    /// Fold the folder under the ring.
    Fold,
    /// Unfold the folder under the ring.
    Unfold,
    /// Give the keys back to the page.
    Leave,
}

impl FocusKey {
    /// The key in the tab strip, where Left and Right walk along the row. On a
    /// folder, `folded` says whether it is, and they fold or unfold it first.
    #[must_use]
    pub fn across(self, folded: Option<bool>) -> Self {
        match (self, folded) {
            (Self::Fold, Some(false)) | (Self::Unfold, Some(true)) => self,
            (Self::Fold, _) => Self::Up,
            (Self::Unfold, _) => Self::Down,
            _ => self,
        }
    }
}

/// What `code` with `held` does in the sidebar. `None` lets the key through, so
/// menu shortcuts such as ⌘T still work.
#[must_use]
pub fn focus_key(code: u16, held: Held) -> Option<FocusKey> {
    let plain = !held.shift && !held.control && !held.option && !held.command;
    Some(match code {
        code::UP if plain => FocusKey::Up,
        code::DOWN if plain => FocusKey::Down,
        code::HOME if plain => FocusKey::First,
        code::END if plain => FocusKey::Last,
        code::UP if held.command && !held.option => FocusKey::First,
        code::DOWN if held.command && !held.option => FocusKey::Last,
        code::RETURN | code::ENTER if held.control && !held.command => FocusKey::Menu,
        code::RETURN | code::ENTER | code::SPACE if plain => FocusKey::Open,
        code::F10 if held.shift && !held.command => FocusKey::Menu,
        code::DELETE | code::FORWARD_DELETE if plain => FocusKey::Close,
        code::LEFT if plain => FocusKey::Fold,
        code::RIGHT if plain => FocusKey::Unfold,
        code::ESCAPE | code::TAB | code::F6 if plain => FocusKey::Leave,
        _ => return None,
    })
}

/// The items the ring can rest on, in the order Up and Down walk them. The tabs
/// hairline is not one: its "Clear" is in the tab menu and VoiceOver.
#[must_use]
pub fn focus_order(items: &[(SidebarItem, impl Sized)]) -> Vec<SidebarItem> {
    items
        .iter()
        .map(|(item, _)| *item)
        .filter(|item| !matches!(item, SidebarItem::Header(_)))
        .collect()
}

/// Where the ring is, while the sidebar has the keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SidebarFocus {
    at: Option<SidebarItem>,
}

impl SidebarFocus {
    /// The item under the ring, or `None` while the page has the keys.
    #[must_use]
    pub fn at(self) -> Option<SidebarItem> {
        self.at
    }

    /// True while the sidebar has the keys.
    #[must_use]
    pub fn is_on(self) -> bool {
        self.at.is_some()
    }

    /// Takes the keys, onto `active` if it is in `order`, else the first item.
    /// Returns false when there is nothing to rest on.
    pub fn start(&mut self, order: &[SidebarItem], active: Option<SidebarItem>) -> bool {
        self.at = active
            .filter(|a| order.contains(a))
            .or_else(|| order.first().copied());
        self.is_on()
    }

    /// Gives the keys back.
    pub fn stop(&mut self) {
        self.at = None;
    }

    /// Moves the ring for `key`. Returns true when it moved.
    pub fn step(&mut self, order: &[SidebarItem], key: FocusKey) -> bool {
        let Some(at) = self.at else { return false };
        let Some(last) = order.len().checked_sub(1) else {
            return false;
        };
        let here = order.iter().position(|i| *i == at).unwrap_or(0);
        let to = match key {
            FocusKey::Up => here.saturating_sub(1),
            FocusKey::Down => (here + 1).min(last),
            FocusKey::First => 0,
            FocusKey::Last => last,
            _ => return false,
        };
        let moved = order[to] != at;
        self.at = Some(order[to]);
        moved
    }

    /// Keeps the ring on a real item after the list changed: on the same item,
    /// else the one that took its place, else the last. Stops when the list is empty.
    pub fn settle(&mut self, before: &[SidebarItem], order: &[SidebarItem]) {
        let Some(at) = self.at else { return };
        if order.contains(&at) {
            return;
        }
        let was = before.iter().position(|i| *i == at).unwrap_or(0);
        self.at = order.get(was.min(order.len().saturating_sub(1))).copied();
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::TabId;

    use super::*;

    #[test]
    fn left_and_right_walk_the_strip_and_fold_first() {
        assert_eq!(FocusKey::Fold.across(None), FocusKey::Up);
        assert_eq!(FocusKey::Unfold.across(None), FocusKey::Down);
        assert_eq!(FocusKey::Unfold.across(Some(true)), FocusKey::Unfold);
        assert_eq!(FocusKey::Unfold.across(Some(false)), FocusKey::Down);
        assert_eq!(FocusKey::Fold.across(Some(false)), FocusKey::Fold);
        assert_eq!(FocusKey::Close.across(None), FocusKey::Close);
    }
    use crate::model::Section;

    fn items() -> Vec<SidebarItem> {
        vec![
            SidebarItem::Essential(TabId::new()),
            SidebarItem::Tab(TabId::new()),
            SidebarItem::NewTab,
            SidebarItem::Tab(TabId::new()),
        ]
    }

    #[test]
    fn plain_keys_move_and_act() {
        let none = Held::default();
        assert_eq!(focus_key(code::UP, none), Some(FocusKey::Up));
        assert_eq!(focus_key(code::DOWN, none), Some(FocusKey::Down));
        assert_eq!(focus_key(code::RETURN, none), Some(FocusKey::Open));
        assert_eq!(focus_key(code::SPACE, none), Some(FocusKey::Open));
        assert_eq!(focus_key(code::DELETE, none), Some(FocusKey::Close));
        assert_eq!(focus_key(code::LEFT, none), Some(FocusKey::Fold));
        assert_eq!(focus_key(code::RIGHT, none), Some(FocusKey::Unfold));
        assert_eq!(focus_key(code::ESCAPE, none), Some(FocusKey::Leave));
        assert_eq!(focus_key(code::F6, none), Some(FocusKey::Leave));
        assert_eq!(focus_key(code::HOME, none), Some(FocusKey::First));
        assert_eq!(focus_key(code::END, none), Some(FocusKey::Last));
    }

    #[test]
    fn menus_open_from_the_keyboard() {
        let control = Held {
            control: true,
            ..Held::default()
        };
        let shift = Held {
            shift: true,
            ..Held::default()
        };
        assert_eq!(focus_key(code::RETURN, control), Some(FocusKey::Menu));
        assert_eq!(focus_key(code::F10, shift), Some(FocusKey::Menu));
    }

    #[test]
    fn shortcuts_pass_through() {
        let command = Held {
            command: true,
            ..Held::default()
        };
        let option_command = Held {
            option: true,
            ..command
        };
        // ⌘T, ⌘W and ⌥⌘↓ stay menu shortcuts.
        assert_eq!(focus_key(17, command), None);
        assert_eq!(focus_key(13, command), None);
        assert_eq!(focus_key(code::DOWN, option_command), None);
        assert_eq!(focus_key(code::DELETE, command), None);
        assert_eq!(focus_key(code::DOWN, command), Some(FocusKey::Last));
        // Letters go on to the page or the menu.
        assert_eq!(focus_key(0, Held::default()), None);
    }

    #[test]
    fn the_hairline_takes_no_focus() {
        let tab = SidebarItem::Tab(TabId::new());
        let order = focus_order(&[(SidebarItem::Header(Section::Tabs), ()), (tab, ())]);
        assert_eq!(order, vec![tab]);
    }

    #[test]
    fn focus_starts_on_the_active_tab() {
        let order = items();
        let mut focus = SidebarFocus::default();
        assert!(!focus.is_on());
        assert!(focus.start(&order, Some(order[3])));
        assert_eq!(focus.at(), Some(order[3]));
        focus.stop();
        assert!(focus.start(&order, Some(SidebarItem::Tab(TabId::new()))));
        assert_eq!(focus.at(), Some(order[0]));
        assert!(!SidebarFocus::default().start(&[], None));
    }

    #[test]
    fn the_ring_walks_and_stops_at_the_ends() {
        let order = items();
        let mut focus = SidebarFocus::default();
        focus.start(&order, None);
        assert!(!focus.step(&order, FocusKey::Up));
        assert!(focus.step(&order, FocusKey::Down));
        assert_eq!(focus.at(), Some(order[1]));
        assert!(focus.step(&order, FocusKey::Last));
        assert!(!focus.step(&order, FocusKey::Down));
        assert!(focus.step(&order, FocusKey::First));
        assert_eq!(focus.at(), Some(order[0]));
        assert!(!focus.step(&order, FocusKey::Open));
    }

    #[test]
    fn closing_the_focused_tab_moves_the_ring_on() {
        let before = items();
        let mut focus = SidebarFocus::default();
        focus.start(&before, Some(before[1]));
        let after = vec![before[0], before[2], before[3]];
        focus.settle(&before, &after);
        assert_eq!(focus.at(), Some(before[2]));
        // The last tab gone: the ring takes the new last.
        focus.start(&before, Some(before[3]));
        focus.settle(&before, &before[..3]);
        assert_eq!(focus.at(), Some(before[2]));
        focus.settle(&before[..3], &[]);
        assert!(!focus.is_on());
    }
}
