//! Zen's session JSON: workspaces, folders and pinned tabs.
//!
//! Two shapes hold the same window data:
//!
//! - `zen-sessions.jsonlz4`, Zen's own store since its session manager, keeps one
//!   window-like object at the top: `spaces`, `tabs`, `folders` and `groups`.
//! - Firefox's `sessionstore.jsonlz4`, which older Zen versions extend, keeps a
//!   `windows` list. Each window carries Zen's `spaces` and `folders`, and pinned
//!   tabs are synced across windows, so the first window with spaces is enough.
//!
//! A tab is Firefox's tab state plus Zen's fields: `pinned`, `zenEssential`,
//! `zenWorkspace` (the tab's `zen-workspace-id`), `zenStaticLabel` (a title the
//! human set) and `groupId` (its folder). Its page is `entries[index - 1]`.

use serde_json::Value;

use super::layout::{Folder, Pin, Sidebar, Space};

/// Reads a decoded session file of either shape.
pub(super) fn parse(root: &Value) -> Sidebar {
    if root.get("windows").is_some() {
        let windows = list(root, "windows")
            .iter()
            .chain(list(root, "_closedWindows"));
        let mut first = None;
        for window in windows {
            let sidebar = parse_window(window);
            if !sidebar.spaces.is_empty() {
                return sidebar;
            }
            first.get_or_insert(sidebar);
        }
        return first.unwrap_or_default();
    }
    parse_window(root)
}

/// Reads one window-like object.
fn parse_window(window: &Value) -> Sidebar {
    let mut spaces: Vec<(f64, Space)> = list(window, "spaces")
        .iter()
        .filter_map(|s| {
            let id = text(s, "uuid")?;
            let name = text(s, "name").unwrap_or_default();
            let position = s.get("position").and_then(Value::as_f64).unwrap_or(0.0);
            Some((position, Space { id, name }))
        })
        .collect();
    // Stable, so spaces without a position keep Zen's order.
    spaces.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut folders: Vec<Folder> = list(window, "folders").iter().filter_map(folder).collect();
    for group in list(window, "groups") {
        if let Some(group) = folder(group)
            && !folders.iter().any(|f| f.id == group.id)
        {
            folders.push(group);
        }
    }

    Sidebar {
        spaces: spaces.into_iter().map(|(_, s)| s).collect(),
        folders,
        pins: list(window, "tabs").iter().filter_map(pin).collect(),
    }
}

/// A folder or tab group. A split view adds no level, so it has no name.
fn folder(value: &Value) -> Option<Folder> {
    let id = text(value, "id")?;
    let split = flag(value, "splitViewGroup") || flag(value, "splitView");
    let name = if split {
        String::new()
    } else {
        text(value, "name").unwrap_or_default()
    };
    Some(Folder {
        id,
        name,
        parent: text(value, "parentId"),
    })
}

/// A pinned tab or Essential. Other tabs are left out.
fn pin(tab: &Value) -> Option<Pin> {
    let essential = flag(tab, "zenEssential");
    if !essential && !flag(tab, "pinned") {
        return None;
    }
    let entries = tab.get("entries").and_then(Value::as_array)?;
    // `index` counts from 1. Without it, the last page is the current one.
    let at = tab
        .get("index")
        .and_then(Value::as_u64)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| i.checked_sub(1))
        .unwrap_or(entries.len().saturating_sub(1));
    let entry = entries.get(at).or_else(|| entries.last())?;
    let url = text(entry, "url")?;
    let title = text(tab, "zenStaticLabel")
        .filter(|t| !t.trim().is_empty())
        .or_else(|| text(entry, "title"))
        .unwrap_or_default();
    Some(Pin {
        url,
        title,
        space: text(tab, "zenWorkspace").filter(|s| !s.is_empty()),
        folder: text(tab, "groupId").filter(|s| !s.is_empty()),
        essential,
    })
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}"))
    }

    const TABS: &str = r#"[
      { "pinned": true, "zenWorkspace": "w1", "index": 2,
        "entries": [ { "url": "https://old.test/", "title": "Old" },
                     { "url": "https://a.test/", "title": "A" } ] },
      { "pinned": true, "zenWorkspace": "w1", "groupId": "f1", "zenStaticLabel": "Mine",
        "entries": [ { "url": "https://b.test/", "title": "B" } ] },
      { "pinned": false, "zenWorkspace": "w1",
        "entries": [ { "url": "https://loose.test/", "title": "Loose" } ] },
      { "pinned": true, "zenEssential": true, "zenWorkspace": "w2", "zenStaticLabel": " ",
        "entries": [ { "url": "https://e.test/", "title": "E" } ] },
      { "pinned": true, "zenWorkspace": "w2", "entries": [] }
    ]"#;

    #[test]
    fn reads_zen_sessions() {
        let root = json(&format!(
            r#"{{
              "spaces": [
                {{ "uuid": "w2", "name": "Home", "position": 2000 }},
                {{ "uuid": "w1", "name": "Work", "position": 1000 }}
              ],
              "folders": [
                {{ "id": "f1", "name": "Docs", "parentId": null }},
                {{ "id": "sv", "name": "x", "splitViewGroup": true, "parentId": "f1" }}
              ],
              "groups": [ {{ "id": "f1", "name": "Ignored" }}, {{ "id": "g", "name": "Group" }} ],
              "tabs": {TABS}
            }}"#
        ));
        let sidebar = parse(&root);
        let names: Vec<_> = sidebar.spaces.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Work", "Home"]);
        let folders: Vec<_> = sidebar
            .folders
            .iter()
            .map(|f| (f.id.as_str(), f.name.as_str()))
            .collect();
        assert_eq!(folders, [("f1", "Docs"), ("sv", ""), ("g", "Group")]);
        assert_eq!(
            sidebar.pins,
            [
                Pin {
                    url: "https://a.test/".into(),
                    title: "A".into(),
                    space: Some("w1".into()),
                    folder: None,
                    essential: false,
                },
                Pin {
                    url: "https://b.test/".into(),
                    title: "Mine".into(),
                    space: Some("w1".into()),
                    folder: Some("f1".into()),
                    essential: false,
                },
                Pin {
                    url: "https://e.test/".into(),
                    title: "E".into(),
                    space: Some("w2".into()),
                    folder: None,
                    essential: true,
                },
            ]
        );
    }

    #[test]
    fn reads_the_first_window_with_spaces_from_sessionstore() {
        let root = json(&format!(
            r#"{{
              "windows": [
                {{ "tabs": [] }},
                {{ "spaces": [ {{ "uuid": "w1", "name": "Work" }} ], "tabs": {TABS} }}
              ],
              "_closedWindows": []
            }}"#
        ));
        let sidebar = parse(&root);
        assert_eq!(sidebar.spaces.len(), 1);
        assert_eq!(sidebar.pins.len(), 3);
    }

    #[test]
    fn a_session_without_spaces_keeps_its_pins() {
        let root = json(&format!(r#"{{ "windows": [ {{ "tabs": {TABS} }} ] }}"#));
        let sidebar = parse(&root);
        assert!(sidebar.spaces.is_empty());
        assert_eq!(sidebar.pins.len(), 3);
        assert!(parse(&json(r#"{ "windows": [] }"#)).is_empty());
        assert!(parse(&json("[]")).is_empty());
    }
}
