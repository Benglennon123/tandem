//! Zen's older sidebar store: the `zen_workspaces` and `zen_pins` tables in
//! `places.sqlite`.
//!
//! Zen kept workspaces and pinned tabs there before its session manager moved them
//! into `zen-sessions.jsonlz4`. Columns came and went between versions, so each is
//! read by name and a missing one counts as empty.

use rusqlite::{Connection, Row};

use super::layout::{Folder, Pin, Sidebar, Space};

/// Workspace names from `zen_workspaces`, in the sidebar's order. Empty when the
/// table is missing.
pub(super) fn spaces(conn: &Connection) -> Vec<Space> {
    let mut rows: Vec<(f64, i64, Space)> = rows(conn, "zen_workspaces", |row| {
        let id = column::<String>(row, "uuid")?;
        let name = column::<String>(row, "name").unwrap_or_default();
        let position = column::<f64>(row, "position").unwrap_or(0.0);
        let created = column::<i64>(row, "created_at").unwrap_or(0);
        Some((position, created, Space { id, name }))
    });
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, s)| s).collect()
}

/// Workspaces, folders and pinned tabs from both tables.
pub(super) fn sidebar(conn: &Connection) -> Sidebar {
    let mut pins: Vec<(f64, PinRow)> = rows(conn, "zen_pins", |row| {
        let position = column::<f64>(row, "position").unwrap_or(0.0);
        Some((position, PinRow::read(row)?))
    });
    pins.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sidebar = Sidebar {
        spaces: spaces(conn),
        ..Sidebar::default()
    };
    for (_, row) in pins {
        if row.is_group {
            sidebar.folders.push(Folder {
                id: row.id,
                name: row.title,
                parent: row.parent,
            });
        } else if let Some(url) = row.url {
            sidebar.pins.push(Pin {
                url,
                title: row.title,
                space: row.space,
                folder: row.parent,
                essential: row.essential,
            });
        }
    }
    sidebar
}

/// One row of `zen_pins`: a pinned tab, or a folder when `is_group` is set.
struct PinRow {
    id: String,
    title: String,
    url: Option<String>,
    space: Option<String>,
    parent: Option<String>,
    essential: bool,
    is_group: bool,
}

impl PinRow {
    fn read(row: &Row<'_>) -> Option<Self> {
        Some(Self {
            id: column::<String>(row, "uuid")?,
            title: column::<String>(row, "title").unwrap_or_default(),
            url: column::<String>(row, "url"),
            space: column::<String>(row, "workspace_uuid").filter(|s| !s.is_empty()),
            parent: column::<String>(row, "folder_parent_uuid").filter(|s| !s.is_empty()),
            essential: column::<i64>(row, "is_essential").is_some_and(|v| v != 0),
            is_group: column::<i64>(row, "is_group").is_some_and(|v| v != 0),
        })
    }
}

/// Every row of `table` that `read` accepts. Empty when the table is missing.
fn rows<T>(conn: &Connection, table: &str, read: impl Fn(&Row<'_>) -> Option<T>) -> Vec<T> {
    let Ok(mut stmt) = conn.prepare(&format!("SELECT * FROM {table}")) else {
        return Vec::new();
    };
    let Ok(mut rows) = stmt.query([]) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        if let Some(item) = read(row) {
            out.push(item);
        }
    }
    out
}

/// A column by name, or `None` when it is missing, null or of another type.
fn column<T: rusqlite::types::FromSql>(row: &Row<'_>, name: &str) -> Option<T> {
    row.get::<_, Option<T>>(name).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "CREATE TABLE zen_workspaces (uuid TEXT, name TEXT, position INTEGER, created_at INTEGER);
             INSERT INTO zen_workspaces VALUES ('w2', 'Home', 2, 1), ('w1', 'Work', 1, 2);
             CREATE TABLE zen_pins (uuid TEXT, title TEXT, url TEXT, workspace_uuid TEXT,
               position INTEGER, is_essential INTEGER, is_group INTEGER, folder_parent_uuid TEXT);
             INSERT INTO zen_pins VALUES
               ('p2', 'B', 'https://b.test/', 'w1', 3, 0, 0, 'f1'),
               ('f1', 'Docs', NULL, 'w1', 2, 0, 1, NULL),
               ('p1', 'A', 'https://a.test/', 'w1', 1, 0, 0, NULL),
               ('e1', 'E', 'https://e.test/', NULL, 0, 1, 0, NULL);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        conn
    }

    #[test]
    fn reads_workspaces_and_pins() {
        let sidebar = sidebar(&db());
        let names: Vec<_> = sidebar.spaces.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Work", "Home"]);
        assert_eq!(sidebar.folders.len(), 1);
        let urls: Vec<_> = sidebar.pins.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://e.test/", "https://a.test/", "https://b.test/"]
        );
        assert!(sidebar.pins[0].essential);
        assert_eq!(sidebar.pins[2].folder.as_deref(), Some("f1"));
    }

    #[test]
    fn older_columns_and_missing_tables_are_fine() {
        let conn = Connection::open_in_memory().unwrap_or_else(|e| panic!("{e}"));
        assert!(sidebar(&conn).is_empty());
        conn.execute_batch(
            "CREATE TABLE zen_pins (uuid TEXT, title TEXT, url TEXT, workspace_uuid TEXT, position INTEGER);
             INSERT INTO zen_pins VALUES ('p1', 'A', 'https://a.test/', 'w1', 1);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let sidebar = sidebar(&conn);
        assert_eq!(sidebar.pins.len(), 1);
        assert!(!sidebar.pins[0].essential);
    }
}
