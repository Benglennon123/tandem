//! Page comments in the engine: the human's comment mode, and finding a comment's
//! element again. See ADR 0058.
//!
//! In comment mode the human's tab gets a DevTools session for as long as the mode is
//! on. Chromium's own inspect highlight follows the pointer, so nothing is added to
//! the page to hover, and a click picks the element under it instead of reaching the
//! page. The pins are drawn by a script in an isolated world, so the page's scripts
//! never see it. An agent's page uses the same script to find a comment's element and
//! to describe one for a comment of its own.
//!
//! The scripts and the messages are built and read here, as pure functions with
//! tests. [`human`] runs the mode on a tab and [`agent`] adds the agent page's part.

#[cfg(all(feature = "cef", target_os = "macos"))]
mod agent;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod human;

use serde_json::{Value, json};
use tandem_core::comment::{ElementTarget, MAX_CONTEXT_BYTES, Rect, Size};

/// The page code that finds and describes elements.
const LOCATE: &str = include_str!("locate.js");

/// The page code that draws pins.
const PINS: &str = include_str!("pins.js");

/// The isolated world the pins live in.
pub(crate) const WORLD: &str = "tandem-comments";

/// Space kept around an element in its screenshot, in CSS pixels.
const SHOT_PAD: f64 = 24.0;

/// The largest side a comment's screenshot gets, in CSS pixels.
const SHOT_MAX: f64 = 1_200.0;

/// One pin the human sees in comment mode, with its colors from the chrome.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// The comment's ID.
    pub id: String,
    /// What the pin says, such as `3`.
    pub label: String,
    /// Where its element is.
    pub target: ElementTarget,
    /// The pin's fill, a CSS color.
    pub fill: String,
    /// Its text color.
    pub text: String,
    /// The ring around it.
    pub ring: String,
}

/// An element the human clicked in comment mode, with what a comment keeps of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    /// The page's URL.
    pub url: String,
    /// The page's title.
    pub title: String,
    /// How to find the element again.
    pub target: ElementTarget,
    /// A short outline of the element and what is around it.
    pub context: String,
    /// The viewport, in CSS pixels.
    pub viewport: Size,
    /// Where the element is in the viewport, in CSS pixels, to place the comment box.
    pub view: Rect,
    /// A PNG of the element and a little around it.
    pub screenshot: Option<Vec<u8>>,
}

/// What comment mode tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum CommentEvent {
    /// The human clicked an element with no comment. Picking goes on, so a click
    /// elsewhere picks again.
    Picked(Box<Picked>),
    /// A comment's element is outlined and in view: the human clicked it, or the
    /// app asked with [`human::CommentMode::select`].
    Showing {
        /// The comment's ID.
        id: String,
        /// Where its element is in the viewport, in CSS pixels.
        view: Rect,
        /// The viewport, in CSS pixels.
        viewport: Size,
    },
    /// The IDs of the pins found on the page now. Sent when it changes.
    Found(Vec<String>),
    /// Comment mode could not start or stopped on its own, such as when the page
    /// closed.
    Ended,
}

/// The `Overlay.setInspectMode` parameters: picking on, with a quiet ink highlight
/// and no tooltip, or off.
pub(crate) fn inspect(on: bool) -> Value {
    if !on {
        return json!({ "mode": "none" });
    }
    let ink = |a: f64| json!({ "r": 34, "g": 32, "b": 28, "a": a });
    json!({
        "mode": "searchForNode",
        "highlightConfig": {
            "showInfo": false,
            "showStyles": false,
            "showRulers": false,
            "showExtensionLines": false,
            "showAccessibilityInfo": false,
            "contentColor": ink(0.10),
            "paddingColor": ink(0.05),
            "borderColor": ink(0.18),
            "marginColor": ink(0.0),
        },
    })
}

/// The node an `Overlay.inspectNodeRequested` event picked.
pub(crate) fn picked_node(params: &Value) -> Option<i64> {
    params.get("backendNodeId")?.as_i64()
}

/// The function `Runtime.callFunctionOn` runs on an element to describe it.
pub(crate) fn describe_function() -> String {
    format!("function() {{\n{LOCATE}\nreturn tandemDescribe(this);\n}}")
}

/// The expression that installs the pin script in its world, once.
pub(crate) fn install() -> String {
    format!("(() => {{\nif (globalThis.__tandemPins) return;\n{LOCATE}\n{PINS}\n}})()")
}

/// The expression that finds `target` and returns the element, or `null`.
pub(crate) fn find(target: &ElementTarget) -> String {
    let target = serde_json::to_string(target).unwrap_or_else(|_| "{}".to_owned());
    format!("(() => {{\n{LOCATE}\nreturn tandemLocate({target});\n}})()")
}

/// The expression that sets the pins and returns the IDs found.
pub(crate) fn set_pins(pins: &[Pin]) -> String {
    let list: Vec<Value> = pins
        .iter()
        .map(|p| {
            json!({
                "id": p.id, "label": p.label, "target": p.target,
                "fill": p.fill, "text": p.text, "ring": p.ring,
            })
        })
        .collect();
    format!(
        "globalThis.__tandemPins ? __tandemPins.set({}) : null",
        Value::Array(list)
    )
}

/// The expression that outlines one pin's element and scrolls to it, or takes the
/// outline away for `None`. It returns where the element is, or `null`.
pub(crate) fn select(id: Option<&str>) -> String {
    let id = id.map_or(Value::Null, |id| Value::String(id.to_owned()));
    format!("globalThis.__tandemPins ? __tandemPins.select({id}) : null")
}

/// The function run on a clicked element, in the pins' world: the comment it has,
/// if any, and where it is.
pub(crate) const EXISTING: &str = "function() {
  const r = this.getBoundingClientRect();
  return {
    id: globalThis.__tandemPins ? __tandemPins.idOf(this) : null,
    view: { x: r.left, y: r.top, width: r.width, height: r.height },
    viewport: { width: innerWidth, height: innerHeight },
  };
}";

/// Where an element is, from `{ view, viewport }`.
pub(crate) fn shown(value: &Value) -> Option<(Rect, Size)> {
    let view = rect(value.get("view")?)?;
    let n = |k: &str| {
        value
            .get("viewport")
            .and_then(|v| v.get(k))
            .and_then(Value::as_f64)
            .map(|n| n.max(0.0).round() as u32)
    };
    Some((
        view,
        Size {
            width: n("width")?,
            height: n("height")?,
        },
    ))
}

/// The IDs a pin expression returned, or `None` when the script was not there.
pub(crate) fn found_ids(value: &Value) -> Option<Vec<String>> {
    Some(
        value
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
    )
}

fn rect(v: &Value) -> Option<Rect> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64);
    Some(Rect {
        x: n("x")?,
        y: n("y")?,
        width: n("width")?,
        height: n("height")?,
    })
}

/// What `tandemDescribe` returned, with the role and name the accessibility tree
/// gave: the target, where it is in the viewport, and the viewport.
pub(crate) fn described(
    value: &Value,
    role: &str,
    name: &str,
) -> Option<(ElementTarget, Rect, Size)> {
    let text = |k: &str| value.get(k).and_then(Value::as_str).unwrap_or_default();
    let size = |k: &str| {
        value
            .get("viewport")
            .and_then(|v| v.get(k))
            .and_then(Value::as_f64)
            .map_or(0, |n| n.max(0.0).round() as u32)
    };
    let target = ElementTarget {
        role: role.to_owned(),
        name: tandem_core::comment::clip(name, 120),
        css: text("css").to_owned(),
        tag: text("tag").to_owned(),
        text: text("text").to_owned(),
        rect: rect(value.get("rect")?)?,
    };
    let view = rect(value.get("view")?)?;
    let viewport = Size {
        width: size("width"),
        height: size("height"),
    };
    Some((target, view, viewport))
}

/// The `Page.captureScreenshot` parameters for an element at `doc`, in document
/// coordinates, with a little room around it.
pub(crate) fn shot(doc: &Rect) -> Value {
    let x = (doc.x - SHOT_PAD).max(0.0);
    let y = (doc.y - SHOT_PAD).max(0.0);
    let width = (doc.width + SHOT_PAD * 2.0).clamp(1.0, SHOT_MAX);
    let height = (doc.height + SHOT_PAD * 2.0).clamp(1.0, SHOT_MAX);
    json!({
        "format": "png",
        "clip": { "x": x, "y": y, "width": width, "height": height, "scale": 1 },
        "captureBeyondViewport": true,
    })
}

/// Roles that only wrap, which the outline leaves out unless they have a name.
const WRAPPERS: &[&str] = &[
    "generic",
    "none",
    "presentation",
    "InlineTextBox",
    "LineBreak",
];

/// A short outline of the element with `backend` and what is around it, from an
/// `Accessibility.getPartialAXTree` result fetched with its relatives: its nearest
/// ancestors, its siblings, and its children, the element marked `<- this`.
pub(crate) fn context(reply: &Value, backend: i64) -> String {
    let Some(nodes) = reply.get("nodes").and_then(Value::as_array) else {
        return String::new();
    };
    let field = |n: &Value, key: &str| {
        n.get(key)
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let by_id = |id: &str| {
        nodes
            .iter()
            .find(|n| n.get("nodeId").and_then(Value::as_str) == Some(id))
    };
    let shown = |n: &Value| {
        let ignored = n.get("ignored").and_then(Value::as_bool).unwrap_or(false);
        let role = field(n, "role");
        !ignored && !(WRAPPERS.contains(&role.as_str()) && field(n, "name").is_empty())
    };
    let line = |n: &Value| {
        let role = field(n, "role");
        let role = if role == "StaticText" {
            "text".to_owned()
        } else {
            role
        };
        let name = tandem_core::comment::clip(&field(n, "name"), 80);
        if name.is_empty() {
            role
        } else {
            format!("{role} \"{name}\"")
        }
    };
    let Some(target) = nodes
        .iter()
        .find(|n| n.get("backendDOMNodeId").and_then(Value::as_i64) == Some(backend))
    else {
        return String::new();
    };
    let mut ancestors = Vec::new();
    let mut up = target
        .get("parentId")
        .and_then(Value::as_str)
        .and_then(by_id);
    while let Some(n) = up {
        if ancestors.len() >= 32 {
            break;
        }
        ancestors.push(n);
        up = n.get("parentId").and_then(Value::as_str).and_then(by_id);
    }
    let parent = ancestors.first().copied();
    let kept: Vec<&Value> = ancestors
        .iter()
        .rev()
        .copied()
        .filter(|n| shown(n))
        .collect();
    let kept = &kept[kept.len().saturating_sub(3)..];
    let mut out = Vec::new();
    for (depth, n) in kept.iter().enumerate() {
        out.push(format!("{}{}", "  ".repeat(depth), line(n)));
    }
    let depth = kept.len();
    let children = |n: &Value| -> Vec<&Value> {
        n.get("childIds")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(|id| by_id(id.as_str()?)).collect())
            .unwrap_or_default()
    };
    let siblings = parent.map(children).unwrap_or_else(|| vec![target]);
    for n in siblings {
        let me = std::ptr::eq(n, target);
        if !me && !shown(n) {
            continue;
        }
        let mark = if me { "  <- this" } else { "" };
        out.push(format!("{}{}{mark}", "  ".repeat(depth), line(n)));
        if me {
            for c in children(n).into_iter().filter(|c| shown(c)).take(12) {
                out.push(format!("{}{}", "  ".repeat(depth + 1), line(c)));
            }
        }
        if out.len() >= 40 {
            break;
        }
    }
    let mut text = String::new();
    for l in out {
        if text.len() + l.len() + 1 > MAX_CONTEXT_BYTES {
            break;
        }
        text.push_str(&l);
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_uses_a_quiet_ink_highlight_with_no_tooltip() {
        let on = inspect(true);
        assert_eq!(on["mode"], "searchForNode");
        assert_eq!(on["highlightConfig"]["showInfo"], false);
        assert_eq!(on["highlightConfig"]["contentColor"]["r"], 34);
        assert_eq!(inspect(false), json!({ "mode": "none" }));
    }

    #[test]
    fn the_scripts_carry_the_locator() {
        assert!(describe_function().contains("return tandemDescribe(this);"));
        assert!(install().contains("if (globalThis.__tandemPins) return;"));
        assert!(install().contains("function tandemLocate"));
        let t = ElementTarget {
            css: "main > button".into(),
            tag: "button".into(),
            ..ElementTarget::default()
        };
        let f = find(&t);
        assert!(
            f.contains(r#"return tandemLocate({"css":"main > button","tag":"button""#),
            "{f}"
        );
        assert!(select(Some("c\"1")).contains(r#"select("c\"1")"#));
        assert!(select(None).contains("select(null)"));
        let v = json!({ "view": { "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 }, "viewport": { "width": 800.0, "height": 600.0 } });
        let (r, s) = shown(&v).unwrap();
        assert!((r.height - 4.0).abs() < f64::EPSILON);
        assert_eq!(
            s,
            Size {
                width: 800,
                height: 600
            }
        );
    }

    #[test]
    fn pins_go_in_as_json() {
        let pins = [Pin {
            id: "c1".into(),
            label: "1".into(),
            target: ElementTarget::default(),
            fill: "#22201C".into(),
            text: "#FBFAF6".into(),
            ring: "#FBFAF6".into(),
        }];
        let e = set_pins(&pins);
        assert!(
            e.starts_with("globalThis.__tandemPins ? __tandemPins.set([{"),
            "{e}"
        );
        assert!(e.contains(r##""fill":"#22201C""##));
        assert_eq!(
            found_ids(&json!(["c1", 2, "c3"])),
            Some(vec!["c1".into(), "c3".into()])
        );
        assert_eq!(found_ids(&Value::Null), None);
    }

    #[test]
    fn a_description_reads_into_a_target() {
        let v = json!({
            "css": "#pay", "tag": "button", "text": "Pay now",
            "rect": { "x": 10.0, "y": 900.0, "width": 80.0, "height": 30.0 },
            "view": { "x": 10.0, "y": 100.0, "width": 80.0, "height": 30.0 },
            "viewport": { "width": 1280.4, "height": 800.0 },
        });
        let (t, view, size) = described(&v, "button", "Pay now").unwrap();
        assert_eq!(t.css, "#pay");
        assert_eq!(t.role, "button");
        assert!((t.rect.y - 900.0).abs() < f64::EPSILON);
        assert!((view.y - 100.0).abs() < f64::EPSILON);
        assert_eq!(
            size,
            Size {
                width: 1280,
                height: 800
            }
        );
        assert!(described(&json!({}), "", "").is_none());
    }

    #[test]
    fn a_screenshot_keeps_room_around_and_stays_on_the_page() {
        let s = shot(&Rect {
            x: 10.0,
            y: 100.0,
            width: 80.0,
            height: 30.0,
        });
        assert_eq!(s["clip"]["x"], 0.0);
        assert_eq!(s["clip"]["y"], 76.0);
        assert_eq!(s["clip"]["width"], 128.0);
        let huge = shot(&Rect {
            x: 0.0,
            y: 0.0,
            width: 5_000.0,
            height: 5_000.0,
        });
        assert_eq!(huge["clip"]["width"], SHOT_MAX);
    }

    #[test]
    fn the_context_shows_ancestors_siblings_and_children() {
        let node = |id: &str,
                    role: &str,
                    name: &str,
                    parent: Option<&str>,
                    kids: &[&str],
                    backend: i64| {
            json!({
                "nodeId": id, "ignored": false,
                "role": { "value": role }, "name": { "value": name },
                "parentId": parent, "childIds": kids, "backendDOMNodeId": backend,
            })
        };
        let reply = json!({ "nodes": [
            node("1", "main", "", None, &["2"], 1),
            node("2", "generic", "", Some("1"), &["3", "4", "5"], 2),
            node("3", "heading", "Cart", Some("2"), &[], 3),
            node("4", "cell", "Total $42", Some("2"), &["6"], 4),
            node("5", "button", "Pay", Some("2"), &[], 5),
            node("6", "StaticText", "Total $42", Some("4"), &[], 6),
        ]});
        let text = context(&reply, 4);
        assert_eq!(
            text,
            "main\n  heading \"Cart\"\n  cell \"Total $42\"  <- this\n    text \"Total $42\"\n  button \"Pay\"\n"
        );
        assert_eq!(context(&reply, 99), "");
    }
}
