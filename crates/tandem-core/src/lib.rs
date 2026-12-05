//! Shared vocabulary for tandem.
//!
//! Every other crate depends on this one, so it stays small and dependency light.
//! It holds plain data only: identifiers, snapshots, agent actions and tab control
//! state. No I/O, no async, no engine code.

pub mod action;
pub mod agents;
pub mod approval;
pub mod comment;
pub mod control;
pub mod dialog;
pub mod evaluate;
pub mod flags;
pub mod form;
pub mod ids;
pub mod live;
pub mod nav;
pub mod paths;
pub mod permission;
pub mod resource;
pub mod screenshot;
pub mod site;
pub mod site_rule;
pub mod snapshot;
pub mod tailor;
pub mod trail;
pub mod utc_day;
pub mod wait;

pub use action::{Action, ActionRecord, ActionResult, LogEntry};
pub use approval::{Answer, Ask, AskKind};
pub use comment::{Comment, CommentAuthor, CommentState, ElementTarget, NewComment};
pub use control::{Control, HumanTab};
pub use dialog::{DialogAnswer, DialogKind, OpenDialog};
pub use evaluate::{Evaluate, Script};
pub use ids::{ActionId, AgentId, SessionId, TabId};
pub use live::LiveCount;
pub use nav::HistoryStep;
pub use permission::{Decision, SitePermission};
pub use resource::ResourceKind;
pub use screenshot::{PointMap, Screenshot, ScreenshotOptions};
pub use site_rule::{RuleAuthor, SiteRule};
pub use snapshot::{NodeRef, Snapshot, SnapshotMode, SnapshotNode, SnapshotOptions};
pub use tailor::{ActiveTailor, RunAt, SitePattern, TailorSet};
pub use wait::WaitFor;
