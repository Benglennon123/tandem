//! Arc: Chromium `History` and `Bookmarks` under `User Data`, plus spaces, favorites
//! and pinned folders from `StorableSidebar.json`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::{Bookmark, ImportError, Imported, ImportedSidebar, ImportedSpace, Source, chrome};

/// Folder name used for Arc's top-bar favorites.
const FAVORITES_FOLDER: &str = "Favorites";

/// Reads Arc's Chromium profiles under `dir` (`User Data`) and merges any sidebar
/// pinned items from `StorableSidebar.json`.
pub(crate) fn read(dir: &Path, scratch: &Path) -> Result<Imported, ImportError> {
    let mut out = if dir.exists() {
        match chrome::read(Source::Arc, dir, scratch) {
            Ok(imported) => imported,
            Err(ImportError::NotFound(_)) => Imported::default(),
            Err(err) => return Err(err),
        }
    } else {
        Imported::default()
    };
    let sidebar_paths = [
        dir.join("StorableSidebar.json"),
        dir.parent().unwrap_or(dir).join("StorableSidebar.json"),
    ];
    if let Some(path) = sidebar_paths.iter().find(|p| p.exists()) {
        // The sidebar is extra. If only `User Data` was picked, macOS may block it,
        // and the profiles still import.
        match read_sidebar(path) {
            Ok(found) => {
                out.bookmarks
                    .extend(found.sidebar.bookmarks(FAVORITES_FOLDER));
                out.bookmarks.extend(found.loose);
                out.sidebar = found.sidebar;
            }
            Err(error) if !out.history.is_empty() || !out.bookmarks.is_empty() => {
                tracing::warn!(%error, "Arc sidebar not read");
            }
            Err(error) => return Err(error),
        }
    }
    chrome::dedupe(&mut out.bookmarks);
    if out.bookmarks.is_empty() && out.history.is_empty() {
        return Err(ImportError::NotFound(Source::Arc));
    }
    Ok(out)
}

/// What Arc's sidebar file held.
#[derive(Debug, Default)]
struct ArcSidebar {
    /// Favorites and each space's pinned tabs.
    sidebar: ImportedSidebar,
    /// Pinned items under no known space, with their folder path.
    loose: Vec<Bookmark>,
}

/// Parses Arc's `StorableSidebar.json`.
fn read_sidebar(path: &Path) -> Result<ArcSidebar, ImportError> {
    let bytes = fs::read(path).map_err(|e| Source::Arc.io_error(path, e))?;
    let root: Value = serde_json::from_slice(&bytes).map_err(|e| ImportError::Bookmarks {
        path: path.to_owned(),
        reason: e.to_string(),
    })?;
    Ok(parse_sidebar(&root))
}

#[derive(Debug)]
struct Item {
    id: String,
    title: Option<String>,
    parent_id: Option<String>,
    children_ids: Vec<String>,
    kind: ItemKind,
}

#[derive(Debug)]
enum ItemKind {
    Tab {
        url: String,
        tab_title: Option<String>,
    },
    List,
    Container,
}

fn parse_sidebar(root: &Value) -> ArcSidebar {
    let containers = root
        .pointer("/sidebar/containers")
        .or_else(|| root.get("containers"))
        .and_then(Value::as_array);
    let mut out = ArcSidebar::default();
    for container in containers.into_iter().flatten() {
        parse_container(container, &mut out);
    }
    out
}

fn parse_container(container: &Value, out: &mut ArcSidebar) {
    let items = parse_items(container.get("items"));
    if items.is_empty() {
        return;
    }
    let spaces = parse_spaces(container.get("spaces"));
    let top_apps = parse_id_list(container.get("topAppsContainerIDs"));
    let mut visited = std::collections::HashSet::new();

    for top_id in &top_apps {
        let mut tiles = Vec::new();
        walk_item(top_id, &items, &mut Vec::new(), &mut visited, &mut tiles);
        // Favorites are tiles, which hold no folders.
        out.sidebar
            .essentials
            .extend(tiles.into_iter().map(|t| Bookmark {
                folder: Vec::new(),
                ..t
            }));
    }

    for (name, pinned_id) in spaces {
        let mut pinned = Vec::new();
        walk_item(
            &pinned_id,
            &items,
            &mut Vec::new(),
            &mut visited,
            &mut pinned,
        );
        out.sidebar.spaces.push(ImportedSpace { name, pinned });
    }

    // Any remaining root folders or tabs that were not linked under spaces/topApps.
    let mut leftover_ids: Vec<&String> = items
        .values()
        .filter(|item| {
            item.parent_id
                .as_ref()
                .is_none_or(|p| !items.contains_key(p))
        })
        .map(|item| &item.id)
        .collect();
    leftover_ids.sort();
    for id in leftover_ids {
        walk_item(id, &items, &mut Vec::new(), &mut visited, &mut out.loose);
    }
}

fn walk_item(
    id: &str,
    items: &HashMap<String, Item>,
    path: &mut Vec<String>,
    visited: &mut std::collections::HashSet<String>,
    out: &mut Vec<Bookmark>,
) {
    if !visited.insert(id.to_owned()) {
        return;
    }
    let Some(item) = items.get(id) else {
        return;
    };
    match &item.kind {
        ItemKind::Tab { url, tab_title } => {
            let title = item
                .title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| tab_title.as_deref().filter(|s| !s.trim().is_empty()))
                .unwrap_or_default()
                .to_owned();
            out.push(Bookmark {
                title,
                url: url.clone(),
                folder: path.clone(),
            });
        }
        ItemKind::List => {
            let pushed = if let Some(name) = item.title.as_deref().map(str::trim)
                && !name.is_empty()
            {
                path.push(name.to_owned());
                true
            } else {
                false
            };
            for child in &item.children_ids {
                walk_item(child, items, path, visited, out);
            }
            if pushed {
                path.pop();
            }
        }
        ItemKind::Container => {
            for child in &item.children_ids {
                walk_item(child, items, path, visited, out);
            }
        }
    }
}

/// Parses Swift's alternating `[id, obj, id, obj]` or standard `[obj, obj]` array.
fn objects(val: Option<&Value>) -> Vec<&Value> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter().filter(|v| v.is_object()).collect()
}

fn parse_id_list(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Extracts `(space_title, pinned_container_id)` for each space.
fn parse_spaces(val: Option<&Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for space in objects(val) {
        let title = space
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if let Some(containers) = space.get("containerIDs").and_then(Value::as_array) {
            for (i, entry) in containers.iter().enumerate() {
                if entry.as_str() == Some("pinned")
                    && let Some(pinned_id) = containers.get(i + 1).and_then(Value::as_str)
                {
                    out.push((title.clone(), pinned_id.to_owned()));
                }
            }
        }
    }
    out
}

fn parse_items(val: Option<&Value>) -> HashMap<String, Item> {
    let mut map = HashMap::new();
    for obj in objects(val) {
        let Some(id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        let title = obj.get("title").and_then(Value::as_str).map(str::to_owned);
        let parent_id = obj
            .get("parentID")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut children_ids = parse_id_list(obj.get("childrenIds"));
        if children_ids.is_empty() {
            children_ids = parse_id_list(obj.get("childrenIDs"));
        }
        let data = obj.get("data");
        let kind = if let Some(tab) = data.and_then(|d| d.get("tab")) {
            let url = tab
                .get("savedURL")
                .or_else(|| tab.get("url"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let tab_title = tab
                .get("savedTitle")
                .or_else(|| tab.get("title"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            ItemKind::Tab { url, tab_title }
        } else if data.and_then(|d| d.get("list")).is_some()
            || (title.is_some() && !children_ids.is_empty())
        {
            ItemKind::List
        } else {
            ItemKind::Container
        };
        map.insert(
            id.to_owned(),
            Item {
                id: id.to_owned(),
                title,
                parent_id,
                children_ids,
                kind,
            },
        );
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDEBAR: &str = r#"{
      "sidebar": {
        "containers": [
          {},
          {
            "topAppsContainerIDs": ["fav-container"],
            "spaces": [
              "space-1",
              {
                "id": "space-1",
                "title": "Work",
                "containerIDs": ["pinned", "pin-1", "unpinned", "unpin-1"]
              }
            ],
            "items": [
              "fav-container",
              {
                "id": "fav-container",
                "childrenIds": ["fav-tab"],
                "data": { "itemContainer": {} }
              },
              "fav-tab",
              {
                "id": "fav-tab",
                "parentID": "fav-container",
                "data": {
                  "tab": {
                    "savedTitle": "GitHub",
                    "savedURL": "https://github.com/"
                  }
                }
              },
              "pin-1",
              {
                "id": "pin-1",
                "childrenIds": ["folder-1", "loose-tab"],
                "data": { "itemContainer": {} }
              },
              "folder-1",
              {
                "id": "folder-1",
                "title": "Rust",
                "parentID": "pin-1",
                "childrenIds": ["rust-tab"],
                "data": { "list": {} }
              },
              "rust-tab",
              {
                "id": "rust-tab",
                "title": "Custom Docs",
                "parentID": "folder-1",
                "data": {
                  "tab": {
                    "savedTitle": "Docs.rs",
                    "savedURL": "https://docs.rs/"
                  }
                }
              },
              "loose-tab",
              {
                "id": "loose-tab",
                "parentID": "pin-1",
                "data": {
                  "tab": {
                    "savedTitle": "Linear",
                    "savedURL": "https://linear.app/"
                  }
                }
              }
            ]
          }
        ]
      }
    }"#;

    #[test]
    fn parses_arc_sidebar_favorites_spaces_and_folders() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Source::Arc.data_dir(home.path());
        assert!(fs::create_dir_all(&dir).is_ok());
        let sidebar_path = dir.parent().unwrap().join("StorableSidebar.json");
        assert!(fs::write(&sidebar_path, SIDEBAR).is_ok());

        let data =
            crate::read(Source::Arc, home.path(), &home.path().join("s")).unwrap_or_else(|e| {
                panic!("{e}");
            });

        assert_eq!(
            data.bookmarks,
            vec![
                Bookmark {
                    title: "GitHub".into(),
                    url: "https://github.com/".into(),
                    folder: vec!["Favorites".into()],
                },
                Bookmark {
                    title: "Custom Docs".into(),
                    url: "https://docs.rs/".into(),
                    folder: vec!["Work".into(), "Rust".into()],
                },
                Bookmark {
                    title: "Linear".into(),
                    url: "https://linear.app/".into(),
                    folder: vec!["Work".into()],
                },
            ]
        );
        let tiles: Vec<&str> = data
            .sidebar
            .essentials
            .iter()
            .map(|b| b.url.as_str())
            .collect();
        assert_eq!(tiles, ["https://github.com/"]);
        assert!(data.sidebar.essentials[0].folder.is_empty());
        assert_eq!(data.sidebar.spaces.len(), 1);
        let work = &data.sidebar.spaces[0];
        assert_eq!(work.name, "Work");
        let pinned: Vec<(&str, &[String])> = work
            .pinned
            .iter()
            .map(|b| (b.url.as_str(), b.folder.as_slice()))
            .collect();
        assert_eq!(
            pinned,
            [
                ("https://docs.rs/", &["Rust".to_owned()][..]),
                ("https://linear.app/", &[][..]),
            ]
        );
    }
}
