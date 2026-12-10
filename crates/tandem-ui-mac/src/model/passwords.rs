//! The passwords page in Settings: which logins show, what is open, and how long an
//! unlock lasts. See ADR 0075.
//!
//! Plain data with the time passed in. `mac::settings::passwords` draws it, asks for
//! Touch ID and talks to the store. The only password here is the one on screen, in a
//! buffer wiped when it goes.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::model::password_save::shown as one_line;

/// How long one Touch ID or Mac password lasts, while the page stays open.
pub const UNLOCK: Duration = Duration::from_secs(120);

/// How long a copied password stays on the clipboard.
pub const CLIPBOARD: Duration = Duration::from_secs(60);

/// Rows shown before "Show more", so a long list opens and searches at once.
pub const ROWS: usize = 100;

/// Stands in for a hidden password, whatever its length.
pub const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Lists the passwords page in Settings. Off until the app says passwords are on.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether Settings lists the passwords page.
#[must_use]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// One saved login, without its password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// Names it to the store.
    pub id: i32,
    /// Its site, such as `https://example.com`.
    pub origin: String,
    /// The username, which may be empty.
    pub username: String,
}

impl Login {
    /// The site as the list shows it.
    #[must_use]
    pub fn site(&self) -> String {
        site(&self.origin)
    }

    /// The username as the list shows it.
    #[must_use]
    pub fn name(&self) -> String {
        let name = one_line(&self.username);
        if name.is_empty() {
            "No username".to_owned()
        } else {
            name
        }
    }
}

/// A site tandem never offers to save on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeverSite {
    /// Names it to the store.
    pub realm: String,
    /// The site, such as `https://example.com`.
    pub origin: String,
}

/// What the store answered when asked for the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listed {
    /// The logins and the never-saved sites.
    Ready(Vec<Login>, Vec<NeverSite>),
    /// macOS did not hand over the key. The logins are still there.
    NoKey,
    /// Something else went wrong.
    Failed,
}

/// `origin` as the list shows it: the host, without `www.`. Plain HTTP says so, since
/// it is another site to the password manager.
fn site(origin: &str) -> String {
    let host = origin.strip_prefix("https://").unwrap_or(origin);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// Which half of the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Half {
    /// Saved logins.
    #[default]
    Saved,
    /// Sites never saved.
    Never,
}

/// What was just copied from the open login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// The username.
    Username,
    /// The password.
    Password,
}

/// What Touch ID was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Put the password on screen.
    Show,
    /// Put it on the clipboard.
    Copy,
}

impl Want {
    /// Why, in macOS's prompt: "tandem is trying to …".
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::Show => "show a saved password",
            Self::Copy => "copy a saved password",
        }
    }
}

/// A page with no list on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blank {
    /// What happened.
    pub title: &'static str,
    /// What it means, and what to do.
    pub body: &'static str,
    /// Offers the import.
    pub import: bool,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A login, closed.
    Login(Login),
    /// The open login, with its details.
    Open(Login),
    /// A deleted login and the way back.
    Deleted(Login),
    /// A site never saved.
    Never(NeverSite),
}

/// Where the list stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Loading,
    Ready,
    NoKey,
    Failed,
}

/// The page.
#[derive(Default)]
pub struct PasswordsPage {
    state: State,
    logins: Vec<Login>,
    never: Vec<NeverSite>,
    /// Deleted since the page opened, and still to undo.
    deleted: HashSet<i32>,
    half: Half,
    query: String,
    open: Option<i32>,
    password: Option<Zeroizing<String>>,
    copied: Option<Copied>,
    unlocked_until: Option<Instant>,
    limit: usize,
    problem: Option<&'static str>,
}

impl std::fmt::Debug for PasswordsPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordsPage")
            .field("state", &self.state)
            .field("logins", &self.logins.len())
            .field("shown", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

impl PasswordsPage {
    /// A page that waits for its list.
    #[must_use]
    pub fn new() -> Self {
        Self {
            limit: ROWS,
            ..Self::default()
        }
    }

    /// The store's list arrived. Logins deleted since the page opened keep their row.
    pub fn listed(&mut self, listed: Listed) {
        let (mut logins, mut never) = match listed {
            Listed::Ready(logins, never) => (logins, never),
            other => {
                self.hide();
                self.open = None;
                self.state = if other == Listed::NoKey {
                    State::NoKey
                } else {
                    State::Failed
                };
                return;
            }
        };
        self.state = State::Ready;
        let held: HashSet<i32> = logins.iter().map(|l| l.id).collect();
        self.deleted.retain(|id| !held.contains(id));
        logins.extend(
            self.logins
                .drain(..)
                .filter(|l| self.deleted.contains(&l.id)),
        );
        logins.sort_by_cached_key(|l| (l.site(), l.username.to_lowercase(), l.id));
        never.sort_by_cached_key(|n| site(&n.origin));
        self.logins = logins;
        self.never = never;
        if self.open.is_some_and(|id| !held.contains(&id)) {
            self.hide();
            self.open = None;
        }
    }

    /// The words in place of a list, if there is none.
    #[must_use]
    pub fn blank(&self) -> Option<Blank> {
        match self.state {
            State::Loading => Some(Blank {
                title: "",
                body: "",
                import: false,
            }),
            State::NoKey => Some(Blank {
                title: "Couldn't open your passwords",
                body: "macOS didn't give tandem the key it keeps in your Keychain. Your \
                       logins are still saved, but tandem can't show, fill or save any until \
                       it has the key. Quit tandem and open it again to try once more.",
                import: false,
            }),
            State::Failed => Some(Blank {
                title: "Couldn't load your passwords",
                body: "Your logins are still saved. Open this page again to try once more.",
                import: false,
            }),
            State::Ready if self.logins.is_empty() && self.never.is_empty() => Some(Blank {
                title: "No passwords yet",
                body: "Sign in to a site and tandem offers to save the login. Or bring your \
                       logins from another browser.",
                import: true,
            }),
            State::Ready => None,
        }
    }

    /// How many logins and never-saved sites there are.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        (self.logins.len() - self.deleted.len(), self.never.len())
    }

    /// The half showing.
    #[must_use]
    pub fn half(&self) -> Half {
        self.half
    }

    /// The other half was picked.
    pub fn show_half(&mut self, half: Half) {
        self.half = half;
        self.close();
        self.limit = ROWS;
    }

    /// The human typed in the search field.
    pub fn search(&mut self, query: &str) {
        self.query = query.trim().to_lowercase();
        self.close();
        self.limit = ROWS;
    }

    /// Shows the next rows of a long list.
    pub fn more(&mut self) {
        self.limit += ROWS;
    }

    /// The rows to show, and how many more there are.
    #[must_use]
    pub fn rows(&self) -> (Vec<Row>, usize) {
        let all: Vec<Row> = match self.half {
            Half::Saved => self
                .logins
                .iter()
                .filter(|l| self.finds(&[&l.origin, &l.username]))
                .map(|l| {
                    if self.deleted.contains(&l.id) {
                        Row::Deleted(l.clone())
                    } else if self.open == Some(l.id) {
                        Row::Open(l.clone())
                    } else {
                        Row::Login(l.clone())
                    }
                })
                .collect(),
            Half::Never => self
                .never
                .iter()
                .filter(|n| self.finds(&[&n.origin]))
                .map(|n| Row::Never(n.clone()))
                .collect(),
        };
        let more = all.len().saturating_sub(self.limit);
        (all.into_iter().take(self.limit).collect(), more)
    }

    fn finds(&self, fields: &[&str]) -> bool {
        self.query.is_empty()
            || fields
                .iter()
                .any(|f| f.to_lowercase().contains(&self.query))
    }

    /// The line in place of rows, when none show.
    #[must_use]
    pub fn none_line(&self) -> &'static str {
        match (self.query.is_empty(), self.half) {
            (false, Half::Saved) => "No login matches.",
            (false, Half::Never) => "No site matches.",
            (true, Half::Saved) => "No passwords saved.",
            (true, Half::Never) => "No sites here.",
        }
    }

    /// Opens a login's details, or closes them.
    pub fn toggle(&mut self, id: i32) {
        let was = self.open;
        self.close();
        if was != Some(id) {
            self.open = Some(id);
        }
    }

    /// The open login.
    #[must_use]
    pub fn open_login(&self) -> Option<&Login> {
        self.logins.iter().find(|l| Some(l.id) == self.open)
    }

    fn close(&mut self) {
        self.hide();
        self.open = None;
    }

    /// True while an unlock lasts.
    #[must_use]
    pub fn unlocked(&self, now: Instant) -> bool {
        self.unlocked_until.is_some_and(|until| now < until)
    }

    /// The human passed Touch ID or gave the Mac's password.
    pub fn unlock(&mut self, now: Instant) {
        self.unlocked_until = Some(now + UNLOCK);
        self.problem = None;
    }

    /// Ends the unlock and takes the password off the screen.
    pub fn lock(&mut self) {
        self.unlocked_until = None;
        self.hide();
    }

    /// The password on screen.
    #[must_use]
    pub fn password(&self) -> Option<&str> {
        self.password.as_ref().map(|p| p.as_str())
    }

    /// A login's password arrived to show. Dropped unless that login is still open and
    /// the unlock still lasts.
    pub fn reveal(&mut self, id: i32, password: Zeroizing<String>, now: Instant) {
        if self.open == Some(id) && self.unlocked(now) {
            self.problem = None;
            self.copied = None;
            self.password = Some(password);
        }
    }

    /// Takes the password off the screen. The unlock goes on.
    pub fn hide(&mut self) {
        self.password = None;
        self.copied = None;
        self.problem = None;
    }

    /// Something of the open login went on the clipboard.
    pub fn copied(&mut self, what: Copied) {
        self.copied = Some(what);
        self.problem = None;
    }

    /// What was just copied.
    #[must_use]
    pub fn just_copied(&self) -> Option<Copied> {
        self.copied
    }

    /// The store deleted a login. Its row offers the way back.
    pub fn deleted(&mut self, id: i32) {
        self.close();
        self.deleted.insert(id);
    }

    /// The store put a login back.
    pub fn restored(&mut self, id: i32) {
        self.problem = None;
        self.deleted.remove(&id);
    }

    /// The store lets a site offer again.
    pub fn unblocked(&mut self, realm: &str) {
        self.problem = None;
        self.never.retain(|n| n.realm != realm);
    }

    /// Something did not work. Shown until the next thing does.
    pub fn fail(&mut self, problem: &'static str) {
        self.problem = Some(problem);
    }

    /// What did not work.
    #[must_use]
    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    /// The small line under the open login.
    #[must_use]
    pub fn note(&self, now: Instant) -> &'static str {
        if self.copied == Some(Copied::Password) {
            "Clears from the clipboard in 60 seconds."
        } else if self.unlocked(now) {
            "Unlocked for 2 minutes."
        } else {
            "Show and Copy ask for Touch ID or your Mac's password."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(id: i32, origin: &str, username: &str) -> Login {
        Login {
            id,
            origin: origin.into(),
            username: username.into(),
        }
    }

    fn page() -> PasswordsPage {
        let mut page = PasswordsPage::new();
        page.listed(Listed::Ready(
            vec![
                login(1, "https://www.harbour.example", "june"),
                login(2, "https://alder.example", "Zed"),
                login(3, "https://alder.example", "amy"),
            ],
            vec![NeverSite {
                realm: "https://clinic.example/".into(),
                origin: "https://clinic.example".into(),
            }],
        ));
        page
    }

    fn ids(page: &PasswordsPage) -> Vec<i32> {
        page.rows()
            .0
            .iter()
            .filter_map(|r| match r {
                Row::Login(l) | Row::Open(l) | Row::Deleted(l) => Some(l.id),
                Row::Never(_) => None,
            })
            .collect()
    }

    fn secret() -> Zeroizing<String> {
        Zeroizing::new("made-up".into())
    }

    #[test]
    fn logins_sort_by_site_then_username() {
        let page = page();
        assert_eq!(ids(&page), [3, 2, 1]);
        assert_eq!(page.counts(), (3, 1));
        assert_eq!(login(1, "https://www.a.test", "").site(), "a.test");
        assert_eq!(login(1, "http://a.test:81", "").site(), "http://a.test:81");
        assert_eq!(login(1, "https://a.test", " \n").name(), "No username");
    }

    #[test]
    fn search_reads_sites_and_usernames_and_closes_the_open_login() {
        let mut page = page();
        let now = Instant::now();
        page.toggle(1);
        page.unlock(now);
        page.reveal(1, secret(), now);
        page.search(" ZED ");
        assert_eq!(ids(&page), [2]);
        assert_eq!(page.password(), None);
        page.search("harb");
        assert_eq!(ids(&page), [1]);
        page.search("nothing");
        assert!(page.rows().0.is_empty());
        assert_eq!(page.none_line(), "No login matches.");
    }

    #[test]
    fn a_password_shows_only_for_the_open_login_while_unlocked() {
        let mut page = page();
        let now = Instant::now();
        page.toggle(1);
        page.reveal(1, secret(), now);
        assert_eq!(page.password(), None, "locked");
        page.unlock(now);
        page.reveal(2, secret(), now);
        assert_eq!(page.password(), None, "another login");
        page.reveal(1, secret(), now + UNLOCK);
        assert_eq!(page.password(), None, "too late");
        page.reveal(1, secret(), now);
        assert_eq!(page.password(), Some("made-up"));
        page.toggle(2);
        assert_eq!(page.password(), None, "opening another hides it");
    }

    #[test]
    fn hiding_keeps_the_unlock_and_locking_ends_it() {
        let mut page = page();
        let now = Instant::now();
        page.toggle(1);
        page.unlock(now);
        page.reveal(1, secret(), now);
        page.hide();
        assert_eq!(page.password(), None);
        assert!(page.unlocked(now));
        assert!(!page.unlocked(now + UNLOCK));
        page.reveal(1, secret(), now);
        page.lock();
        assert_eq!(page.password(), None);
        assert!(!page.unlocked(now));
    }

    #[test]
    fn a_deleted_login_keeps_its_row_until_it_is_back() {
        let mut page = page();
        page.toggle(2);
        page.deleted(2);
        assert_eq!(page.counts(), (2, 1));
        assert!(matches!(page.rows().0[1], Row::Deleted(_)));
        // Listed again without it, as after a change elsewhere.
        page.listed(Listed::Ready(vec![login(1, "https://b.test", "")], vec![]));
        assert_eq!(page.counts(), (1, 0));
        assert_eq!(ids(&page), [2, 1]);
        page.restored(2);
        assert_eq!(page.counts(), (2, 0));
        // A login saved again elsewhere is no longer deleted.
        page.deleted(2);
        page.listed(Listed::Ready(vec![login(2, "https://a.test", "")], vec![]));
        assert_eq!(page.counts(), (1, 0));
        assert!(matches!(page.rows().0[0], Row::Login(_)));
    }

    #[test]
    fn never_saved_sites_have_their_own_half() {
        let mut page = page();
        page.show_half(Half::Never);
        assert_eq!(page.rows().0.len(), 1);
        page.unblocked("https://clinic.example/");
        assert!(page.rows().0.is_empty());
        assert_eq!(page.none_line(), "No sites here.");
    }

    #[test]
    fn an_empty_store_and_a_sealed_one_read_differently() {
        let mut page = PasswordsPage::new();
        assert_eq!(page.blank().map(|b| b.title), Some(""));
        page.listed(Listed::Ready(vec![], vec![]));
        assert!(page.blank().is_some_and(|b| b.import));
        page.listed(Listed::NoKey);
        assert!(page.blank().is_some_and(|b| b.body.contains("still saved")));
        page.listed(Listed::Failed);
        assert!(page.blank().is_some_and(|b| !b.import));
    }

    #[test]
    fn a_long_list_shows_in_steps() {
        let mut page = PasswordsPage::new();
        let many = (0..250)
            .map(|i| login(i, &format!("https://s{i:03}.test"), ""))
            .collect();
        page.listed(Listed::Ready(many, vec![]));
        assert_eq!((page.rows().0.len(), page.rows().1), (100, 150));
        page.more();
        assert_eq!((page.rows().0.len(), page.rows().1), (200, 50));
        page.search("s24");
        assert_eq!((page.rows().0.len(), page.rows().1), (10, 0));
    }

    #[test]
    fn debug_never_prints_the_password_on_screen() {
        let mut page = page();
        let now = Instant::now();
        page.toggle(1);
        page.unlock(now);
        page.reveal(1, secret(), now);
        assert!(!format!("{page:?}").contains("made-up"));
    }
}
