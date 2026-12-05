//! The trail: what an agent did in a tab, as plain steps for the human to read.
//!
//! The broker makes a [`Step`] for each action that worked and the chrome words
//! it. Nothing here holds a ref, and typed text only where the broker was sure
//! the field was not secret. See ADR 0033. A [`Frame`] is a picture of the tab
//! after a step, for the replay. See ADR 0034.

use crate::action::ScrollTo;

/// The node a step acted on, as the agent saw it in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Role, such as `button` or `textbox`.
    pub role: String,
    /// Accessible name. May be empty.
    pub name: String,
}

impl Target {
    /// A target with this role and name.
    #[must_use]
    pub fn new(role: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            name: name.into(),
        }
    }
}

/// One thing an agent did in a tab. `None` for a target means the broker never
/// saw that node in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Loaded a URL. `to` is its host and path, never its user, query or fragment.
    Went {
        /// Host and path.
        to: String,
    },
    /// Went back in history.
    Back,
    /// Went forward in history.
    Forward,
    /// Loaded the page again.
    Reload,
    /// The tab arrived on a new page, after any step.
    Landed {
        /// The page's title. May be empty.
        title: String,
        /// Host and path.
        place: String,
    },
    /// Clicked a node.
    Clicked {
        /// What it clicked.
        target: Option<Target>,
    },
    /// Clicked a point, outside the tree.
    ClickedAt {
        /// CSS pixels from the left.
        x: u32,
        /// CSS pixels from the top.
        y: u32,
    },
    /// Typed into a field.
    Typed {
        /// The field.
        into: Option<Target>,
        /// What it typed. `None` when the field may be secret.
        text: Option<String>,
        /// Pressed Enter afterwards.
        submitted: bool,
    },
    /// Set several fields at once. Values are never kept.
    Filled {
        /// The fields, in order.
        fields: Vec<Option<Target>>,
    },
    /// Chose options in a select.
    Selected {
        /// The select.
        target: Option<Target>,
        /// The options, by value or label.
        values: Vec<String>,
    },
    /// Moved the pointer over a node.
    Hovered {
        /// The node.
        target: Option<Target>,
    },
    /// Dragged one node onto another.
    Dragged {
        /// What it dragged.
        from: Option<Target>,
        /// Where it dropped it.
        to: Option<Target>,
    },
    /// Pressed a key.
    Pressed {
        /// A named key such as `Enter`. `None` for a single character, which may be
        /// part of a password.
        key: Option<String>,
    },
    /// Scrolled the page or a node.
    Scrolled {
        /// Where to.
        to: ScrollTo,
        /// The node, when not the page.
        target: Option<Target>,
    },
    /// Chose files for a file input.
    Uploaded {
        /// The input.
        target: Option<Target>,
        /// How many files.
        files: usize,
    },
    /// Waited for text to show or go.
    Waited {
        /// Text it waited for.
        text: Option<String>,
        /// Text it waited to go.
        gone: Option<String>,
    },
    /// Answered a JavaScript dialog. The text it entered is never kept.
    AnsweredDialog {
        /// OK rather than Cancel.
        accepted: bool,
    },
    /// Read the whole page.
    Read,
    /// Read part of the page, or looked for text on it.
    ReadPart {
        /// The node it read within. `None` for the page, or a node never seen.
        part: Option<Target>,
        /// Text it looked for, in the agent's words.
        query: Option<String>,
    },
    /// Took a screenshot.
    Screenshot {
        /// One node rather than the viewport.
        part: Option<Target>,
        /// The whole page, not just what is in view.
        full_page: bool,
    },
    /// Ran a script in the page. Says what the broker saw it do. See ADR 0041.
    Ran(ScriptDid),
    /// Saved a rule for the site, which every agent there is told. See ADR 0051.
    AddedRule {
        /// The site, such as `bank.example`.
        site: String,
        /// The rule.
        text: String,
    },
    /// Removed a rule it added earlier in the session.
    RemovedRule {
        /// The site, such as `bank.example`.
        site: String,
        /// The rule.
        text: String,
    },
    /// Tried a tailor on its own tab. See ADR 0052.
    TriedTailor,
    /// Handed a tailor to the human for review.
    ProposedTailor {
        /// The tailor's name.
        name: String,
    },
    /// Opened one of the human's page comments to work on it. See ADR 0058.
    OpenedComment {
        /// What the comment says.
        text: String,
    },
    /// Resolved a page comment, with a reply.
    ResolvedComment {
        /// What the comment says.
        text: String,
    },
    /// Left a page comment of its own for the human.
    AddedComment {
        /// What it said.
        text: String,
    },
}

/// What a script did in the page and what it read, as the broker watched it.
/// Field values and the answer's values are never kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptDid {
    /// Where it moved the page, as host and path.
    pub went: Option<String>,
    /// What it clicked, in order.
    pub clicked: Vec<Target>,
    /// The fields whose value it changed.
    pub filled: Vec<Target>,
    /// How many forms it sent.
    pub submitted: usize,
    /// Which way it scrolled the page: up or down.
    pub scrolled: Option<ScrollTo>,
    /// It changed the page's content in some other way.
    pub changed: bool,
    /// The shape of what it returned.
    pub answer: Answer,
    /// It ran for a second or more.
    pub slow: bool,
}

/// The shape of a script's answer, never its values. Field names are the agent's
/// words, made plain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Answer {
    /// Nothing, or null.
    #[default]
    Nothing,
    /// True or false.
    Flag,
    /// A number.
    Number,
    /// Text, by its number of lines.
    Text {
        /// Lines of text, at least 1.
        lines: usize,
    },
    /// A list.
    List {
        /// How many items.
        items: usize,
        /// What the items are, such as `videos`, when the agent named the list.
        noun: Option<String>,
        /// The fields each item holds, such as `title`.
        fields: Vec<String>,
    },
    /// One object.
    Record {
        /// Its fields.
        fields: Vec<String>,
    },
}

/// What a [`Mark`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkShape {
    /// A ring around a point, for a click, a hover or a drop.
    Ring,
    /// A box around a node, for a field typed into, chosen in or uploaded to.
    Box,
}

/// Where a step happened on its [`Frame`], in image pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// Ring or box.
    pub shape: MarkShape,
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A picture of an agent's tab after a step, for the human's replay. It never
/// leaves the Mac and no agent can read it. See ADR 0034.
#[derive(Clone, PartialEq)]
pub struct Frame {
    /// The viewport as JPEG.
    pub jpeg: Vec<u8>,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Where the step happened, when its target is still on the page.
    pub mark: Option<Mark>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("bytes", &self.jpeg.len())
            .field("width", &self.width)
            .field("height", &self.height)
            .field("mark", &self.mark)
            .finish()
    }
}
