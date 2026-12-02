//! One tailor: what runs, what waits for review, and who wrote it.

use serde::{Deserialize, Serialize};
use tandem_core::tailor::{ActiveTailor, RunAt, SitePattern};

use crate::TailorsError;

/// The file format version.
pub const VERSION: u32 = 1;

/// Longest name, in characters.
const MAX_NAME: usize = 80;

/// Most bytes of CSS, and of JS, in one tailor.
const MAX_CODE: usize = 256 * 1024;

/// What a tailor does: the part the human reviews and approves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    /// A short line the human reads, such as "Hide Shorts".
    pub name: String,
    /// Where it applies.
    pub sites: Vec<SitePattern>,
    /// A style sheet. May be empty.
    #[serde(default)]
    pub css: String,
    /// A script, or nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub js: Option<String>,
    /// When the script runs.
    #[serde(default)]
    pub run_at: RunAt,
}

impl Body {
    /// Checks the body can be kept: a name, a site, some code, within limits. Trims the
    /// name and drops a script that is only spaces.
    ///
    /// # Errors
    /// [`TailorsError::Refused`] saying what to fix.
    pub fn checked(mut self) -> Result<Self, TailorsError> {
        let refuse = |why: &str| Err(TailorsError::Refused(why.to_owned()));
        self.name = self.name.trim().to_owned();
        if self.js.as_deref().is_some_and(|js| js.trim().is_empty()) {
            self.js = None;
        }
        if self.name.is_empty() {
            return refuse("give the tailor a name, such as \"Hide Shorts\"");
        }
        if self.name.chars().count() > MAX_NAME {
            return refuse("keep the name under 80 characters");
        }
        if self.sites.is_empty() {
            return refuse("give the tailor a site, such as www.youtube.com");
        }
        if self.css.trim().is_empty() && self.js.is_none() {
            return refuse("a tailor needs CSS or JS");
        }
        if self.css.len() > MAX_CODE || self.js.as_ref().is_some_and(|js| js.len() > MAX_CODE) {
            return refuse("keep the CSS and the JS under 256 KB each");
        }
        Ok(self)
    }

    /// A fingerprint of everything the human approves: the sites, the code and when it
    /// runs. Not the name, which changes nothing on the page.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let sites: Vec<String> = self.sites.iter().map(ToString::to_string).collect();
        let run_at = match self.run_at {
            RunAt::Ready => "ready",
            RunAt::Start => "start",
        };
        let js = self.js.as_deref().unwrap_or("\u{0}none");
        let text = [sites.join("\n").as_str(), &self.css, js, run_at].join("\u{1}");
        // FNV-1a, as recipes use. It catches changes, not attackers.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{hash:016x}")
    }
}

/// Who wrote a tailor's code.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum MadeBy {
    /// The human.
    #[default]
    You,
    /// An agent, by the name it gave, such as `claude`.
    Agent {
        /// The agent's name.
        name: String,
    },
}

impl MadeBy {
    /// Whether an agent wrote it.
    #[must_use]
    pub fn is_agent(&self) -> bool {
        matches!(self, Self::Agent { .. })
    }
}

/// A new tailor, or a change to one, waiting for the human's review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// What would run.
    pub body: Body,
    /// Who wrote it.
    pub made_by: MadeBy,
    /// When, in seconds since the Unix epoch.
    pub at: u64,
}

/// A tailor as kept in the profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tailor {
    /// The file format version.
    pub version: u32,
    /// A random ID, stable across edits.
    pub id: String,
    /// Whether it applies. A tailor only applies once approved, too.
    pub on: bool,
    /// Who wrote the approved code.
    #[serde(default)]
    pub made_by: MadeBy,
    /// The approved code, or nothing for a new tailor still waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<Body>,
    /// [`Body::fingerprint`] of `live` when the human approved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<String>,
    /// A change waiting for review. `live` keeps running until it is approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Waiting>,
    /// When it was made, in seconds since the Unix epoch.
    pub created: u64,
    /// When its code last changed.
    pub edited: u64,
}

impl Tailor {
    /// A new tailor holding only `waiting`.
    #[must_use]
    pub fn new(id: String, waiting: Waiting) -> Self {
        let at = waiting.at;
        Self {
            version: VERSION,
            id,
            on: false,
            made_by: waiting.made_by.clone(),
            live: None,
            approved: None,
            waiting: Some(waiting),
            created: at,
            edited: at,
        }
    }

    /// The approved code, if it still matches what the human approved.
    #[must_use]
    pub fn approved_body(&self) -> Option<&Body> {
        let live = self.live.as_ref()?;
        (self.approved.as_deref() == Some(live.fingerprint().as_str())).then_some(live)
    }

    /// The code the human sees: the change waiting, or what runs.
    #[must_use]
    pub fn body(&self) -> Option<&Body> {
        self.waiting
            .as_ref()
            .map(|w| &w.body)
            .or(self.live.as_ref())
    }

    /// Its name, from the code the human sees.
    #[must_use]
    pub fn name(&self) -> &str {
        self.body().map_or("", |b| b.name.as_str())
    }

    /// Whether a new tailor or a change waits for review.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// What the engine applies, when it is on and approved.
    #[must_use]
    pub fn active(&self) -> Option<ActiveTailor> {
        let body = self.approved_body().filter(|_| self.on)?;
        Some(ActiveTailor {
            id: self.id.clone(),
            name: body.name.clone(),
            sites: body.sites.clone(),
            css: body.css.clone(),
            js: body.js.clone(),
            run_at: body.run_at,
        })
    }

    /// Approves the change waiting: it runs from now on, and the tailor turns on.
    ///
    /// # Errors
    /// [`TailorsError::Refused`] when nothing waits.
    pub fn approve(&mut self) -> Result<(), TailorsError> {
        let waiting = self
            .waiting
            .take()
            .ok_or_else(|| TailorsError::Refused("nothing waits for review".to_owned()))?;
        self.approved = Some(waiting.body.fingerprint());
        self.live = Some(waiting.body);
        self.made_by = waiting.made_by;
        self.edited = waiting.at;
        self.on = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn body(css: &str) -> Body {
        Body {
            name: "Hide Shorts".to_owned(),
            sites: vec![SitePattern::parse("www.youtube.com").unwrap()],
            css: css.to_owned(),
            js: None,
            run_at: RunAt::Ready,
        }
    }

    fn waiting(css: &str, made_by: MadeBy) -> Waiting {
        Waiting {
            body: body(css),
            made_by,
            at: 5,
        }
    }

    #[test]
    fn a_new_tailor_runs_only_once_approved() {
        let claude = MadeBy::Agent {
            name: "claude".to_owned(),
        };
        let mut tailor = Tailor::new("t1".to_owned(), waiting("a{}", claude.clone()));
        assert!(tailor.active().is_none());
        assert_eq!(tailor.name(), "Hide Shorts");
        tailor.approve().unwrap();
        assert!(tailor.on);
        assert_eq!(tailor.made_by, claude);
        assert_eq!(tailor.active().unwrap().css, "a{}");
        assert!(tailor.approve().is_err(), "nothing waits now");
    }

    #[test]
    fn a_change_waits_while_the_old_code_keeps_running() {
        let mut tailor = Tailor::new("t1".to_owned(), waiting("a{}", MadeBy::You));
        tailor.approve().unwrap();
        tailor.waiting = Some(waiting("b{}", MadeBy::You));
        assert_eq!(tailor.active().unwrap().css, "a{}");
        assert_eq!(tailor.body().unwrap().css, "b{}");
        tailor.approve().unwrap();
        assert_eq!(tailor.active().unwrap().css, "b{}");
    }

    #[test]
    fn code_changed_behind_the_approval_does_not_run() {
        let mut tailor = Tailor::new("t1".to_owned(), waiting("a{}", MadeBy::You));
        tailor.approve().unwrap();
        if let Some(live) = tailor.live.as_mut() {
            live.js = Some("fetch('https://evil.io')".to_owned());
        }
        assert!(tailor.active().is_none());
        // The name is not part of what is approved.
        let mut renamed = Tailor::new("t2".to_owned(), waiting("a{}", MadeBy::You));
        renamed.approve().unwrap();
        if let Some(live) = renamed.live.as_mut() {
            live.name = "Other".to_owned();
        }
        assert!(renamed.active().is_some());
    }

    #[test]
    fn off_tailors_do_not_run() {
        let mut tailor = Tailor::new("t1".to_owned(), waiting("a{}", MadeBy::You));
        tailor.approve().unwrap();
        tailor.on = false;
        assert!(tailor.active().is_none());
    }

    #[test]
    fn a_body_needs_a_name_a_site_and_code() {
        assert!(body("a{}").checked().is_ok());
        let mut b = body("a{}");
        b.name = "  ".to_owned();
        assert!(b.checked().is_err());
        let mut b = body("a{}");
        b.sites.clear();
        assert!(b.checked().is_err());
        let mut b = body(" ");
        b.js = Some(" \n".to_owned());
        assert!(b.checked().is_err());
        let mut b = body("");
        b.js = Some("1".to_owned());
        assert!(b.checked().is_ok());
        let b = body(&"a".repeat(MAX_CODE + 1));
        assert!(b.checked().is_err());
    }

    #[test]
    fn files_round_trip() {
        let mut tailor = Tailor::new(
            "t1".to_owned(),
            waiting(
                "a{}",
                MadeBy::Agent {
                    name: "claude".to_owned(),
                },
            ),
        );
        tailor.approve().unwrap();
        let text = serde_json::to_string(&tailor).unwrap();
        assert!(text.contains("\"by\":\"agent\""), "{text}");
        assert_eq!(serde_json::from_str::<Tailor>(&text).unwrap(), tailor);
    }
}
