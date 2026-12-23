//! The chrome model. Plain data and pure functions, no AppKit.
//!
//! The AppKit layer reads this model to decide what to draw and calls into it
//! when the human does something. Everything here is unit tested.

pub mod access;
pub mod access_off;
pub mod account;
pub mod agent_center;
pub mod agent_mark;
pub mod agent_menu;
pub mod agents;
pub mod ahead;
pub mod appearance;
pub mod approval;
pub mod archive;
pub mod browser;
pub mod closed_panel;
pub(crate) mod closed_rows;
pub mod command;
pub mod connect;
pub mod devtools_dock;
pub mod downloads;
pub mod feedback;
pub mod find;
pub mod folder;
pub mod frame_timing;
pub mod fullscreen;
pub mod fuzzy;
pub mod ghost_history;
pub mod glance;
pub mod history;
pub mod history_rows;
pub mod icon_fit;
pub mod import_setup;
pub mod input;
pub mod key_notice;
pub mod keys;
pub mod last_frame;
pub mod layout;
pub mod licenses;
pub mod link;
pub mod link_rules;
pub mod music_player;
pub mod nearby_sign_in;
pub mod page;
pub mod pages;
pub mod password_save;
pub mod passwords;
pub mod permissions;
pub mod pill;
pub mod pip;
pub mod pointer;
pub mod predict;
pub mod problem;
pub mod profile;
pub mod protected_media;
pub mod quick;
pub mod replay;
pub mod row_spinner;
pub mod saved;
pub mod scripted_session;
pub mod see_through;
pub mod settings_page;
pub mod settings_preview;
pub mod shortcuts_page;
pub mod side_page;
pub mod sidebar;
pub mod sidebar_focus;
pub mod sidebar_scroll;
pub mod sign_in_gate;
pub mod site_icons;
pub mod site_notices;
pub mod site_rules;
pub mod space;
pub mod space_menu;
pub mod split;
pub mod split_drop;
mod split_group;
mod split_menu;
pub mod strip_menu;
pub mod swipe;
pub mod tab;
pub mod tab_ahead;
pub mod tab_card;
pub mod tab_menu;
pub mod tailors;
pub mod takeover;
pub mod trail;
pub mod unload;
pub mod update;
pub mod web_panel;
pub mod welcome;
pub mod windows;
pub mod zoom;

pub use appearance::{Appearance, Tone};
pub use archive::StaleTabs;
pub use browser::{
    AgentTab, Browser, CloseOutcome, ClosedBy, ClosedEntry, ClosedRecord, Folder, FolderId,
    MAX_ESSENTIALS, NavState, Section, SectionEntry, Space, SpaceId, Tab, TabAudio,
};
pub use command::{CommandAction, CommandBar, CommandItem, CommandMode, CommandOutcome};
pub use downloads::{Download, DownloadId, DownloadStatus, DownloadUpdate, Downloads};
pub use find::{FindCount, FindRequest, Finds, TabFind};
pub use history::HistoryLink;
pub use keys::{Command, Shortcut};
pub use pages::{Overcount, PageCounts, PageViews, live_page_views};
pub use profile::{DEFAULT_PROFILE, Profile, Profiles};
pub use row_spinner::RowSpinners;
pub use saved::SavedSession;
pub use sidebar::{Sidebar, SidebarMode};
pub use split::{
    DEFAULT_SPLIT_RATIO, MAX_SPLIT_RATIO, MIN_SPLIT_RATIO, SPLIT_DIVIDER, SplitCommand,
    SplitLayout, SplitPair, SplitPane,
};
pub use takeover::PageInput;
pub use unload::{FrontStep, IdleTabs, UnloadPolicy, UnloadReason, Unloaded, shares};
pub use windows::{WindowId, WindowKind, WindowList};
