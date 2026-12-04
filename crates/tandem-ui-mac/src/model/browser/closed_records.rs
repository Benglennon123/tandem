//! Closed tabs as plain records, so the session file can keep them across a
//! relaunch. A record names its space by index and its folder by name, since
//! tab, space and folder IDs are new each launch.

use std::collections::HashMap;
use std::time::SystemTime;

use super::super::folder::FolderId;
use super::closed_list::ClosedBy;
use super::closing::{ClosedBatch, ClosedTab};
use super::{Browser, Section, Tab};

/// One closed tab as plain data, for saving and restoring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedRecord {
    /// The URL it was on.
    pub url: String,
    /// Its title.
    pub title: String,
    /// The page it was pinned on, for a pinned tab or an Essential.
    pub pinned_url: Option<String>,
    /// Index of the space it closed in, or `None` if that space is gone.
    pub space: Option<usize>,
    /// The section it sat in. An agent's tab comes back among your tabs.
    pub section: Section,
    /// Its place in that section.
    pub index: usize,
    /// The name of the folder it sat in.
    pub folder: Option<String>,
    /// Who closed it.
    pub by: ClosedBy,
    /// When it closed, by the wall clock.
    pub at: SystemTime,
}

impl Browser {
    /// The closed stack as records, oldest batch first, each batch in the order
    /// its tabs closed.
    #[must_use]
    pub fn closed_records(&self) -> Vec<Vec<ClosedRecord>> {
        self.closed
            .iter()
            .map(|batch| batch.iter().map(|c| self.record(c)).collect())
            .collect()
    }

    fn record(&self, c: &ClosedTab) -> ClosedRecord {
        // The agent that opened it is gone after a relaunch, so it comes back yours.
        let (section, index) = match c.section {
            Section::Agents => (Section::Tabs, usize::MAX),
            s => (s, c.index),
        };
        ClosedRecord {
            url: c.tab.url.clone(),
            title: c.tab.title.clone(),
            pinned_url: c.tab.pinned_url.clone(),
            space: self.space_index(c.space).ok(),
            section,
            index,
            folder: c.folder.as_ref().map(|(_, name)| name.clone()),
            by: c.by.clone(),
            at: c.at,
        }
    }

    /// Puts saved closed batches back on the closed stack, oldest first. Tabs in
    /// the same folder come back to one folder: the space's folder of that name,
    /// or a new one made when the first of them reopens.
    pub fn restore_closed(&mut self, batches: Vec<Vec<ClosedRecord>>) {
        let mut folders: HashMap<(usize, Section, String), FolderId> = HashMap::new();
        for records in batches {
            let batch: ClosedBatch = records
                .into_iter()
                .map(|r| self.unrecord(r, &mut folders))
                .collect();
            self.push_closed(batch);
        }
    }

    fn unrecord(
        &mut self,
        r: ClosedRecord,
        folders: &mut HashMap<(usize, Section, String), FolderId>,
    ) -> ClosedTab {
        let index = r.space.filter(|i| *i < self.spaces.len()).unwrap_or(0);
        let section = match r.section {
            Section::Agents => Section::Tabs,
            s => s,
        };
        let folder = r.folder.filter(|_| section.holds_folders()).map(|name| {
            let key = (index, section, name.clone());
            let id = *folders.entry(key).or_insert_with(|| {
                let found = self.spaces[index]
                    .folders
                    .iter()
                    .find(|f| f.section == section && f.name == name)
                    .map(|f| f.id);
                found.unwrap_or_else(|| {
                    let id = FolderId(self.next_folder);
                    self.next_folder += 1;
                    id
                })
            });
            (id, name)
        });
        let mut tab = Tab::new(r.url, r.title);
        tab.pinned_url = r.pinned_url;
        ClosedTab {
            tab,
            space: self.spaces[index].id,
            section,
            index: r.index,
            folder,
            by: r.by,
            at: r.at,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn records_round_trip_through_a_new_browser() {
        let mut b = Browser::new("Home");
        b.add_space("Work");
        let a = b.open_tab("https://a.test/", "A");
        let c = b.open_tab("https://c.test/", "C");
        let d = b.open_tab("https://d.test/", "D");
        b.new_folder(&[c, d], Section::Tabs, Some("Reading"))
            .unwrap();
        b.close_many(&[c, d]);
        b.close(a).unwrap();
        b.mark_archived(&[a]);
        let records = b.closed_records();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0][0].folder.as_deref(), Some("Reading"));

        let mut fresh = Browser::new("Home");
        fresh.add_space("Work");
        fresh.restore_closed(records.clone());
        assert_eq!(fresh.closed_records(), records);
        let list = fresh.closed_entries();
        assert_eq!(list[0].by, ClosedBy::Archive);
        assert_eq!(list[0].title, "A");

        // Both folder tabs come back to one folder, made again.
        assert!(fresh.reopen_closed().is_some());
        assert!(fresh.reopen_closed().is_some());
        let home = fresh.active_space();
        assert_eq!(home.folders().len(), 1);
        assert_eq!(home.folders()[0].name(), "Reading");
        assert_eq!(home.folders()[0].tabs().len(), 2);
    }

    #[test]
    fn an_agents_closed_tab_comes_back_as_yours() {
        let mut b = Browser::new("Home");
        let agent = b.open_agent_tab("claude", "https://a.test/", "A");
        b.close(agent).unwrap();
        b.mark_closed_by_agent(agent);
        let records = b.closed_records();
        assert_eq!(records[0][0].section, Section::Tabs);
        assert_eq!(records[0][0].by, ClosedBy::Agent("claude".into()));

        let mut fresh = Browser::new("Home");
        fresh.restore_closed(records);
        let id = fresh.reopen_closed().unwrap();
        assert_eq!(fresh.active_space().tabs(), &[id]);
        assert!(fresh.tab(id).is_some_and(|t| t.agent.is_none()));
    }

    #[test]
    fn a_gone_space_reopens_in_the_first() {
        let mut fresh = Browser::new("Home");
        let at = SystemTime::now() - Duration::from_secs(90);
        fresh.restore_closed(vec![vec![ClosedRecord {
            url: "https://x.test/".into(),
            title: "X".into(),
            pinned_url: None,
            space: Some(7),
            section: Section::Pinned,
            index: 3,
            folder: None,
            by: ClosedBy::You,
            at,
        }]]);
        assert_eq!(fresh.closed_entries()[0].closed_at, at);
        let id = fresh.reopen_closed().unwrap();
        assert_eq!(fresh.active_space().pinned(), &[id]);
    }
}
