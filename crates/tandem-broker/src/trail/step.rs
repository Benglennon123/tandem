//! Turns an action into a [`Step`], naming its targets and leaving out secrets.

use tandem_core::NodeRef;
use tandem_core::action::Action;
use tandem_core::trail::Step;
use url::Url;

use super::refs::Refs;

/// The step `action` takes, named from what the agent saw in `refs`.
pub(crate) fn step_for(action: &Action, refs: &Refs) -> Step {
    let name = |r: &NodeRef| refs.get(r).map(|k| k.target.clone());
    match action {
        Action::Click { target, .. } => Step::Clicked {
            target: name(target),
        },
        Action::ClickAt { x, y, .. } => Step::ClickedAt { x: *x, y: *y },
        Action::HandleDialog { accept, .. } => Step::AnsweredDialog { accepted: *accept },
        Action::Type {
            target,
            text,
            submit,
            ..
        } => {
            let known = refs.get(target);
            // Only a field the agent saw, and that holds no secret, keeps its text.
            let shown = known.filter(|k| !k.secret).map(|_| text.clone());
            Step::Typed {
                into: known.map(|k| k.target.clone()),
                text: shown,
                submitted: *submit,
            }
        }
        Action::Fill { fields } => Step::Filled {
            fields: fields.iter().map(|f| name(&f.target)).collect(),
        },
        Action::Select { target, values } => Step::Selected {
            target: name(target),
            values: values.clone(),
        },
        Action::Hover { target } => Step::Hovered {
            target: name(target),
        },
        Action::Drag { from, to } => Step::Dragged {
            from: name(from),
            to: name(to),
        },
        Action::PressKey { key, .. } => Step::Pressed {
            key: named_key(key).map(str::to_owned),
        },
        Action::Scroll { target, to, .. } => Step::Scrolled {
            to: *to,
            target: target.as_ref().and_then(name),
        },
        Action::Upload { target, paths } => Step::Uploaded {
            target: name(target),
            files: paths.len(),
        },
        Action::Navigate { url } => Step::Went { to: place(url) },
        Action::Back => Step::Back,
        Action::Forward => Step::Forward,
        Action::Reload => Step::Reload,
        Action::Wait { text, gone, .. } => Step::Waited {
            text: text.clone(),
            gone: gone.clone(),
        },
    }
}

/// `key` when it names a key or a shortcut, such as `Enter` or `Control+a`. `None`
/// for a single character, with or without Shift, which may be part of a password.
fn named_key(key: &str) -> Option<&str> {
    let mut parts: Vec<&str> = key.split('+').collect();
    // A lone "+" is the plus key, a character.
    let last = parts.pop().filter(|k| !k.is_empty()).unwrap_or("+");
    let shortcut = parts
        .iter()
        .any(|m| !m.eq_ignore_ascii_case("shift") && !m.is_empty());
    (shortcut || last.chars().count() > 1).then_some(key)
}

/// Where a URL goes, for the human: host and path. Never the user, password,
/// query or fragment, which may hold secrets.
pub(crate) fn place(url: &Url) -> String {
    match url.host_str() {
        Some(host) => {
            let path = url.path();
            if path == "/" {
                host.to_owned()
            } else {
                format!("{host}{path}")
            }
        }
        None if url.scheme() == "about" => format!("about:{}", url.path()),
        None => format!("a {} page", url.scheme()),
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::SnapshotNode;
    use tandem_core::action::{FieldValue, ScrollTo};
    use tandem_core::trail::Target;

    use super::*;

    fn node(r: &str, role: &str, name: &str) -> SnapshotNode {
        SnapshotNode {
            node_ref: Some(NodeRef::from(r)),
            role: role.into(),
            name: name.into(),
            states: Vec::new(),
            value: None,
            url: None,
            options: Vec::new(),
            children: Vec::new(),
        }
    }

    fn refs() -> Refs {
        let mut refs = Refs::default();
        refs.learn(&[
            node("e1", "searchbox", "Search"),
            node("e2", "textbox", "Password"),
            node("e3", "link", "History"),
            node("e4", "textbox", ""),
        ]);
        refs
    }

    fn act(json: serde_json::Value) -> Action {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn typed_text_shows_only_in_a_field_seen_and_not_secret() {
        let refs = refs();
        let typed = |r: &str| {
            step_for(
                &act(serde_json::json!({"kind":"type","ref":r,"text":"hunter2","submit":true})),
                &refs,
            )
        };
        assert_eq!(
            typed("e1"),
            Step::Typed {
                into: Some(Target::new("searchbox", "Search")),
                text: Some("hunter2".into()),
                submitted: true
            }
        );
        assert!(matches!(typed("e2"), Step::Typed { text: None, .. }));
        assert!(matches!(
            typed("e9"),
            Step::Typed {
                into: None,
                text: None,
                ..
            }
        ));
        assert!(matches!(typed("e4"), Step::Typed { text: Some(_), .. }));
    }

    #[test]
    fn targets_take_their_names_and_fill_keeps_no_values() {
        let refs = refs();
        assert_eq!(
            step_for(&act(serde_json::json!({"kind":"click","ref":"e3"})), &refs),
            Step::Clicked {
                target: Some(Target::new("link", "History"))
            }
        );
        let fill = Action::Fill {
            fields: vec![
                FieldValue {
                    target: NodeRef::from("e1"),
                    value: "x".into(),
                },
                FieldValue {
                    target: NodeRef::from("e2"),
                    value: "secret".into(),
                },
            ],
        };
        let Step::Filled { fields } = step_for(&fill, &refs) else {
            panic!("not a fill");
        };
        assert_eq!(fields.len(), 2);
        assert!(!format!("{fields:?}").contains("secret"));
        assert_eq!(
            step_for(
                &act(serde_json::json!({"kind":"scroll","to":"bottom"})),
                &refs
            ),
            Step::Scrolled {
                to: ScrollTo::Bottom,
                target: None
            }
        );
    }

    #[test]
    fn single_characters_are_not_named() {
        assert_eq!(named_key("Enter"), Some("Enter"));
        assert_eq!(named_key("Control+a"), Some("Control+a"));
        assert_eq!(named_key("Meta+Shift+K"), Some("Meta+Shift+K"));
        assert_eq!(named_key("a"), None);
        assert_eq!(named_key("Shift+A"), None);
        assert_eq!(named_key("+"), None);
        assert_eq!(named_key("é"), None);
    }

    #[test]
    fn places_drop_credentials_queries_and_fragments() {
        let url = |s: &str| Url::parse(s).unwrap();
        assert_eq!(
            place(&url(
                "https://user:pw@en.wikipedia.org/wiki/Main_Page?token=1#top"
            )),
            "en.wikipedia.org/wiki/Main_Page"
        );
        assert_eq!(place(&url("https://example.com/")), "example.com");
        assert_eq!(place(&url("about:blank")), "about:blank");
        assert_eq!(place(&url("data:text/html,hi")), "a data page");
    }
}
