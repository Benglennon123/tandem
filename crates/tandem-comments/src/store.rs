//! The comments of one profile: `<profile>/comments/comments.json`, and a PNG per
//! comment beside it.
//!
//! The file is small, a few hundred comments at most, so the store keeps it in memory
//! and writes it whole after each change, through [`tandem_durable::write`]. Writes
//! happen on a human's action or an agent's call, never in a loop. After each change
//! the store tells its listeners, so the chrome shows an agent's reply at once and
//! the MCP server can tell agents a new comment exists.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tandem_core::comment::{MAX_CONTEXT_BYTES, MAX_TEXT_CHARS, page_key};
use tandem_core::{Comment, CommentAuthor, CommentState, NewComment};

use crate::CommentsError;

/// The folder inside the profile.
pub const DIR: &str = "comments";

/// The file inside it.
const FILE: &str = "comments.json";

/// The most comments one profile keeps.
pub const MAX_COMMENTS: usize = 500;

/// The file's format version.
const VERSION: u32 = 1;

/// What changed, for listeners.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A new comment.
    Added(Comment),
    /// A comment's state, text or reply changed.
    Changed(Comment),
    /// A comment was deleted.
    Removed {
        /// Its ID.
        id: String,
        /// Its page.
        page: String,
    },
}

impl Change {
    /// The page the change is on.
    #[must_use]
    pub fn page(&self) -> &str {
        match self {
            Self::Added(c) | Self::Changed(c) => &c.page,
            Self::Removed { page, .. } => page,
        }
    }
}

/// Called after every change, on the thread that made it.
pub type Listener = Arc<dyn Fn(&Change) + Send + Sync>;

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    version: u32,
    /// The number the next comment's ID takes.
    next: u64,
    comments: Vec<Comment>,
}

/// The comments in one profile. Share it behind an `Arc`.
pub struct CommentStore {
    dir: Option<PathBuf>,
    file: Mutex<Option<File>>,
    listeners: Mutex<Vec<Listener>>,
}

impl std::fmt::Debug for CommentStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommentStore")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Checks and trims a comment's or reply's text.
fn text(raw: &str) -> Result<String, CommentsError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(CommentsError::Empty);
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(CommentsError::TooLong {
            max: MAX_TEXT_CHARS,
        });
    }
    Ok(text.to_owned())
}

/// Cuts `context` to [`MAX_CONTEXT_BYTES`] on a line end.
fn trim_context(context: &str) -> String {
    if context.len() <= MAX_CONTEXT_BYTES {
        return context.to_owned();
    }
    let mut out = String::new();
    for line in context.lines() {
        if out.len() + line.len() + 1 > MAX_CONTEXT_BYTES {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

impl CommentStore {
    /// The store in `<profile>/comments/`. Nothing is read until it is used.
    #[must_use]
    pub fn open(profile: &Path) -> Self {
        Self {
            dir: Some(profile.join(DIR)),
            file: Mutex::new(None),
            listeners: Mutex::default(),
        }
    }

    /// An empty store that lives only in memory. For tests.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            dir: None,
            file: Mutex::new(Some(File {
                version: VERSION,
                next: 1,
                comments: Vec::new(),
            })),
            listeners: Mutex::default(),
        }
    }

    /// The folder the file and screenshots live in. `None` in memory.
    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Calls `listener` after every change.
    pub fn subscribe(&self, listener: Listener) {
        lock(&self.listeners).push(listener);
    }

    /// The full path of a comment's screenshot, if it has one and the store is on disk.
    #[must_use]
    pub fn screenshot_path(&self, comment: &Comment) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(comment.screenshot.as_ref()?))
    }

    /// Every comment, oldest first.
    ///
    /// # Errors
    /// The file and its backup are both damaged.
    pub fn list(&self) -> Result<Vec<Comment>, CommentsError> {
        self.with_file(|f| Ok(f.comments.clone()))
    }

    /// The comments on `url`'s page, oldest first.
    ///
    /// # Errors
    /// As [`CommentStore::list`].
    pub fn for_page(&self, url: &str) -> Result<Vec<Comment>, CommentsError> {
        let Some(page) = page_key(url) else {
            return Ok(Vec::new());
        };
        self.with_file(|f| {
            Ok(f.comments
                .iter()
                .filter(|c| c.page == page)
                .cloned()
                .collect())
        })
    }

    /// The comments on `url`'s site, oldest first.
    ///
    /// # Errors
    /// As [`CommentStore::list`].
    pub fn for_site(&self, url: &str) -> Result<Vec<Comment>, CommentsError> {
        let Some(site) = tandem_core::site::of(url).or_else(|| page_key(url)) else {
            return Ok(Vec::new());
        };
        self.with_file(|f| {
            Ok(f.comments
                .iter()
                .filter(|c| c.site() == site || c.page == site)
                .cloned()
                .collect())
        })
    }

    /// One comment.
    ///
    /// # Errors
    /// [`CommentsError::Unknown`] if there is none.
    pub fn get(&self, id: &str) -> Result<Comment, CommentsError> {
        self.with_file(|f| {
            f.comments
                .iter()
                .find(|c| c.id == id)
                .cloned()
                .ok_or_else(|| CommentsError::Unknown(id.to_owned()))
        })
    }

    /// Keeps a new comment and its screenshot, and returns it.
    ///
    /// # Errors
    /// Empty or long text, a page that is not a web page, a full store, or a write
    /// that failed.
    pub fn add(&self, new: NewComment) -> Result<Comment, CommentsError> {
        let body = text(&new.text)?;
        let page = page_key(&new.url).ok_or_else(|| CommentsError::BadPage(new.url.clone()))?;
        let comment = self.change(|f, dir| {
            if f.comments.len() >= MAX_COMMENTS {
                return Err(CommentsError::Full { max: MAX_COMMENTS });
            }
            let id = format!("c{}", f.next.max(1));
            f.next = f.next.max(1) + 1;
            let screenshot = match (dir, &new.screenshot) {
                (Some(dir), Some(png)) => {
                    let ext = if png.starts_with(&[0xFF, 0xD8]) { "jpg" } else { "png" };
                    let name = format!("{id}.{ext}");
                    let path = dir.join(&name);
                    write_bytes(dir, &path, png)?;
                    Some(name)
                }
                _ => None,
            };
            let at = now();
            let comment = Comment {
                id,
                url: new.url.clone(),
                page,
                title: new.title.clone(),
                text: body,
                by: new.by.clone(),
                target: new.target.clone(),
                context: trim_context(&new.context),
                viewport: new.viewport,
                screenshot,
                state: CommentState::Open,
                reply: None,
                created_at: at,
                updated_at: at,
            };
            f.comments.push(comment.clone());
            Ok(comment)
        })?;
        self.tell(&Change::Added(comment.clone()));
        Ok(comment)
    }

    /// Changes a comment's text. The human edits their own.
    ///
    /// # Errors
    /// Bad text, an unknown ID or a failed write.
    pub fn edit(&self, id: &str, new_text: &str) -> Result<Comment, CommentsError> {
        let body = text(new_text)?;
        self.update(id, |c| c.text = body)
    }

    /// Marks a comment taken by `agent`.
    ///
    /// # Errors
    /// An unknown ID or a failed write.
    pub fn take(&self, id: &str, agent: &str) -> Result<Comment, CommentsError> {
        let agent = agent.to_owned();
        self.update(id, |c| {
            c.state = CommentState::Taken { agent };
        })
    }

    /// Marks a comment done. An agent leaves a reply the human reads.
    ///
    /// # Errors
    /// Bad reply text, an unknown ID or a failed write.
    pub fn resolve(
        &self,
        id: &str,
        reply: Option<(&str, &str)>,
    ) -> Result<Comment, CommentsError> {
        let reply = match reply {
            Some((agent, words)) => Some(tandem_core::comment::Reply {
                agent: agent.to_owned(),
                text: text(words)?,
                at: now(),
            }),
            None => None,
        };
        self.update(id, |c| {
            c.state = CommentState::Done;
            if reply.is_some() {
                c.reply = reply;
            }
        })
    }

    /// Opens a comment again. Its reply stays, so the human sees what was said.
    ///
    /// # Errors
    /// An unknown ID or a failed write.
    pub fn reopen(&self, id: &str) -> Result<Comment, CommentsError> {
        self.update(id, |c| c.state = CommentState::Open)
    }

    /// Hands a taken comment back as open, as when its agent disconnects.
    ///
    /// # Errors
    /// A failed write.
    pub fn release(&self, agent: &str) -> Result<Vec<Comment>, CommentsError> {
        let changed = self.change(|f, _| {
            let mut changed = Vec::new();
            for c in &mut f.comments {
                if matches!(&c.state, CommentState::Taken { agent: a } if a == agent) {
                    c.state = CommentState::Open;
                    c.updated_at = now();
                    changed.push(c.clone());
                }
            }
            Ok(changed)
        })?;
        for c in &changed {
            self.tell(&Change::Changed(c.clone()));
        }
        Ok(changed)
    }

    /// Deletes a comment and its screenshot.
    ///
    /// # Errors
    /// An unknown ID or a failed write.
    pub fn remove(&self, id: &str) -> Result<(), CommentsError> {
        let gone = self.change(|f, dir| {
            let i = f
                .comments
                .iter()
                .position(|c| c.id == id)
                .ok_or_else(|| CommentsError::Unknown(id.to_owned()))?;
            let gone = f.comments.remove(i);
            if let (Some(dir), Some(name)) = (dir, &gone.screenshot) {
                let path = dir.join(name);
                if let Err(error) = std::fs::remove_file(&path) {
                    tracing::debug!(%error, "comment screenshot already gone");
                }
            }
            Ok(gone)
        })?;
        self.tell(&Change::Removed {
            id: gone.id,
            page: gone.page,
        });
        Ok(())
    }

    /// Who wrote `id`, for the rules on who may change what.
    ///
    /// # Errors
    /// [`CommentsError::Unknown`].
    pub fn author(&self, id: &str) -> Result<CommentAuthor, CommentsError> {
        Ok(self.get(id)?.by)
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Comment)) -> Result<Comment, CommentsError> {
        let comment = self.change(|file, _| {
            let c = file
                .comments
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or_else(|| CommentsError::Unknown(id.to_owned()))?;
            f(c);
            c.updated_at = now();
            Ok(c.clone())
        })?;
        self.tell(&Change::Changed(comment.clone()));
        Ok(comment)
    }

    fn tell(&self, change: &Change) {
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener(change);
        }
    }

    /// Runs `f` on the loaded file.
    fn with_file<T>(&self, f: impl FnOnce(&File) -> Result<T, CommentsError>) -> Result<T, CommentsError> {
        let mut guard = lock(&self.file);
        let file = self.loaded(&mut guard)?;
        f(file)
    }

    /// Runs `f` on the loaded file and writes it if `f` succeeds. A failed write
    /// leaves memory as it was.
    fn change<T>(
        &self,
        f: impl FnOnce(&mut File, Option<&Path>) -> Result<T, CommentsError>,
    ) -> Result<T, CommentsError> {
        let mut guard = lock(&self.file);
        let file = self.loaded(&mut guard)?;
        let before = serde_json::to_vec(file).ok();
        let out = f(file, self.dir.as_deref())?;
        if let Some(dir) = &self.dir {
            let path = dir.join(FILE);
            let bytes = serde_json::to_vec_pretty(&*file).map_err(|e| CommentsError::Parse {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
            if let Err(error) = write_bytes(dir, &path, &bytes) {
                if let Some(old) = before.and_then(|b| serde_json::from_slice(&b).ok()) {
                    *file = old;
                }
                return Err(error);
            }
        }
        Ok(out)
    }

    /// The file, read on first use.
    fn loaded<'a>(&self, guard: &'a mut Option<File>) -> Result<&'a mut File, CommentsError> {
        if guard.is_none() {
            *guard = Some(self.read()?);
        }
        guard.as_mut().ok_or_else(|| CommentsError::Unknown(String::new()))
    }

    fn read(&self) -> Result<File, CommentsError> {
        let Some(dir) = &self.dir else {
            return Ok(File::default());
        };
        let path = dir.join(FILE);
        let read = tandem_durable::read(&path, |bytes| {
            serde_json::from_slice::<File>(bytes).map_err(|e| e.to_string())
        });
        match read.value {
            Some(mut file) => {
                if read.from_backup {
                    tracing::warn!("comments file was damaged, using its backup");
                }
                file.version = VERSION;
                let highest = file
                    .comments
                    .iter()
                    .filter_map(|c| c.id.strip_prefix('c')?.parse::<u64>().ok())
                    .max()
                    .unwrap_or(0);
                file.next = file.next.max(highest + 1);
                Ok(file)
            }
            None if read.set_aside.is_empty() => Ok(File {
                version: VERSION,
                next: 1,
                comments: Vec::new(),
            }),
            None => {
                tracing::warn!("comments file and its backup were damaged, starting fresh");
                Err(CommentsError::Parse {
                    path: path.display().to_string(),
                    message: "the file and its backup are damaged, both moved aside".to_owned(),
                })
            }
        }
    }
}

fn write_bytes(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), CommentsError> {
    let io = |source| CommentsError::Io {
        path: path.display().to_string(),
        source,
    };
    std::fs::create_dir_all(dir).map_err(io)?;
    tandem_durable::write(path, bytes).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::comment::{ElementTarget, Size};

    fn new(url: &str, text: &str) -> NewComment {
        NewComment {
            url: url.into(),
            title: "Shop".into(),
            text: text.into(),
            by: CommentAuthor::Human,
            target: ElementTarget {
                role: "button".into(),
                name: "Pay".into(),
                css: "main > button".into(),
                tag: "button".into(),
                ..ElementTarget::default()
            },
            context: "main\n  button \"Pay\"\n".into(),
            viewport: Size {
                width: 1280,
                height: 800,
            },
            screenshot: Some(vec![0x89, b'P', b'N', b'G']),
        }
    }

    #[test]
    fn comments_survive_a_new_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = CommentStore::open(dir.path());
        let c = store
            .add(new("http://localhost:3000/cart?x=1", "  wrong total  "))
            .unwrap();
        assert_eq!(c.id, "c1");
        assert_eq!(c.text, "wrong total");
        assert_eq!(c.page, "http://localhost:3000/cart");
        assert_eq!(c.state, CommentState::Open);
        let png = store.screenshot_path(&c).unwrap();
        assert_eq!(std::fs::read(&png).unwrap(), b"\x89PNG");

        let again = CommentStore::open(dir.path());
        assert_eq!(again.list().unwrap(), vec![c]);
        let next = again.add(new("http://localhost:3000/", "two")).unwrap();
        assert_eq!(next.id, "c2");
    }

    #[test]
    fn pages_and_sites_pick_their_own() {
        let store = CommentStore::in_memory();
        store.add(new("http://localhost:3000/cart", "a")).unwrap();
        store.add(new("http://localhost:3000/cart#pay", "b")).unwrap();
        store.add(new("http://localhost:3000/", "c")).unwrap();
        store.add(new("http://localhost:5173/cart", "d")).unwrap();
        let texts = |v: Vec<Comment>| v.into_iter().map(|c| c.text).collect::<Vec<_>>();
        assert_eq!(
            texts(store.for_page("http://localhost:3000/cart?q").unwrap()),
            ["a", "b"]
        );
        assert_eq!(
            texts(store.for_site("http://localhost:3000/anything").unwrap()),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn a_comment_moves_through_its_states() {
        let store = CommentStore::in_memory();
        let c = store.add(new("https://shop.example/", "too wide")).unwrap();
        let taken = store.take(&c.id, "claude").unwrap();
        assert_eq!(
            taken.state,
            CommentState::Taken {
                agent: "claude".into()
            }
        );
        let done = store
            .resolve(&c.id, Some(("claude", "Capped the width at 320px")))
            .unwrap();
        assert_eq!(done.state, CommentState::Done);
        assert_eq!(done.reply.as_ref().unwrap().text, "Capped the width at 320px");
        let open = store.reopen(&c.id).unwrap();
        assert_eq!(open.state, CommentState::Open);
        assert!(open.reply.is_some(), "the reply stays to read");
        store.remove(&c.id).unwrap();
        assert!(matches!(
            store.get(&c.id),
            Err(CommentsError::Unknown(_))
        ));
    }

    #[test]
    fn an_agent_that_leaves_hands_its_comments_back() {
        let store = CommentStore::in_memory();
        let a = store.add(new("https://shop.example/", "a")).unwrap();
        let b = store.add(new("https://shop.example/", "b")).unwrap();
        store.take(&a.id, "claude").unwrap();
        store.take(&b.id, "codex").unwrap();
        let back = store.release("claude").unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(store.get(&a.id).unwrap().state, CommentState::Open);
        assert!(matches!(store.get(&b.id).unwrap().state, CommentState::Taken { .. }));
    }

    #[test]
    fn bad_text_and_pages_are_refused() {
        let store = CommentStore::in_memory();
        assert!(matches!(
            store.add(new("https://shop.example/", "   ")),
            Err(CommentsError::Empty)
        ));
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(matches!(
            store.add(new("https://shop.example/", &long)),
            Err(CommentsError::TooLong { .. })
        ));
        assert!(matches!(
            store.add(new("about:blank", "hi")),
            Err(CommentsError::BadPage(_))
        ));
    }

    #[test]
    fn listeners_hear_every_change() {
        let store = CommentStore::in_memory();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let h = Arc::clone(&heard);
        store.subscribe(Arc::new(move |c: &Change| {
            let word = match c {
                Change::Added(_) => "added",
                Change::Changed(_) => "changed",
                Change::Removed { .. } => "removed",
            };
            lock(&h).push(word);
        }));
        let c = store.add(new("https://shop.example/", "a")).unwrap();
        store.take(&c.id, "claude").unwrap();
        store.remove(&c.id).unwrap();
        assert_eq!(*lock(&heard), ["added", "changed", "removed"]);
    }

    #[test]
    fn long_context_is_cut_on_a_line() {
        let line = "x".repeat(100);
        let long = format!("{line}\n").repeat(40);
        let cut = trim_context(&long);
        assert!(cut.len() <= MAX_CONTEXT_BYTES);
        assert!(cut.ends_with('\n'));
    }

    #[test]
    fn a_damaged_file_falls_back_to_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = CommentStore::open(dir.path());
        store.add(new("https://shop.example/", "a")).unwrap();
        store.add(new("https://shop.example/", "b")).unwrap();
        std::fs::write(dir.path().join(DIR).join(FILE), b"{ not json").unwrap();
        let again = CommentStore::open(dir.path());
        let texts: Vec<_> = again.list().unwrap().into_iter().map(|c| c.text).collect();
        assert_eq!(texts, ["a"], "the backup holds the file before the last write");
    }
}
