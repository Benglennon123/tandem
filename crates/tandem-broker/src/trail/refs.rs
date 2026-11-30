//! What each ref an agent holds was, so a step can name it, and whether it may
//! hold a secret.

use std::collections::HashMap;

use tandem_core::trail::Target;
use tandem_core::{NodeRef, SnapshotNode};

/// The most refs kept per tab. Past this the cache starts over.
pub(crate) const MAX_REFS: usize = 4_000;

/// Words in a field's name that mark it as secret. Matched as whole words.
const SECRET_WORDS: [&str; 12] = [
    "password",
    "passwort",
    "passcode",
    "passphrase",
    "pin",
    "otp",
    "cvc",
    "cvv",
    "cvv2",
    "csc",
    "secret",
    "2fa",
];

/// Phrases in a field's name that mark it as secret.
const SECRET_PHRASES: [&str; 6] = [
    "one time",
    "security code",
    "verification code",
    "card number",
    "auth code",
    "access code",
];

/// A node the agent saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) target: Target,
    /// Its text may be a password or a code. Typed text is never kept.
    pub(crate) secret: bool,
}

/// Refs a tab's snapshots named, with what they were.
#[derive(Debug, Clone, Default)]
pub(crate) struct Refs {
    known: HashMap<NodeRef, Known>,
}

impl Refs {
    /// Learns every ref in `nodes` and their children. A ref seen again takes its
    /// newer name.
    pub(crate) fn learn(&mut self, nodes: &[SnapshotNode]) {
        for node in nodes {
            if let Some(r) = &node.node_ref {
                if self.known.len() >= MAX_REFS && !self.known.contains_key(r) {
                    self.known.clear();
                }
                let known = Known {
                    target: Target::new(&node.role, node.name.trim()),
                    secret: is_secret(node),
                };
                self.known.insert(r.clone(), known);
            }
            self.learn(&node.children);
        }
    }

    /// What `r` was, if a snapshot named it.
    pub(crate) fn get(&self, r: &NodeRef) -> Option<&Known> {
        self.known.get(r)
    }

    /// How many refs are known.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.known.len()
    }
}

/// True when a field's text may be a secret: its name speaks of one, or its value
/// reads as dots, as Chromium shows a password field.
fn is_secret(node: &SnapshotNode) -> bool {
    let masked = node.value.as_deref().is_some_and(|v| {
        let v = v.trim();
        !v.is_empty() && v.chars().all(|c| matches!(c, '•' | '●' | '*' | '·'))
    });
    masked || secret_name(&node.name)
}

/// True when `name` speaks of a password, a code or a card.
fn secret_name(name: &str) -> bool {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.iter().any(|w| SECRET_WORDS.contains(&w.as_str())) {
        return true;
    }
    let joined = format!(" {} ", words.join(" "));
    SECRET_PHRASES
        .iter()
        .any(|p| joined.contains(&format!(" {p} ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(r: &str, name: &str, value: Option<&str>) -> SnapshotNode {
        SnapshotNode {
            node_ref: Some(NodeRef::from(r)),
            role: "textbox".into(),
            name: name.into(),
            states: Vec::new(),
            value: value.map(str::to_owned),
            url: None,
            options: Vec::new(),
            children: Vec::new(),
        }
    }

    #[test]
    fn names_that_speak_of_secrets_are_secret() {
        for name in [
            "Password",
            "Confirm password",
            "PIN",
            "One-time code",
            "Card number",
            "CVC",
            "Security code",
            "Enter your 2FA code",
        ] {
            assert!(secret_name(name), "{name}");
        }
        for name in [
            "Search",
            "Shipping address",
            "Spinner",
            "Email",
            "Opinion",
            "",
        ] {
            assert!(!secret_name(name), "{name}");
        }
    }

    #[test]
    fn a_dotted_value_is_secret_whatever_the_name() {
        assert!(is_secret(&field("e1", "Key", Some("••••••"))));
        assert!(!is_secret(&field("e1", "Key", Some("hello"))));
        assert!(!is_secret(&field("e1", "Key", Some("  "))));
    }

    #[test]
    fn refs_are_learned_from_nested_nodes_and_start_over_when_full() {
        let mut parent = field("e1", "Form", None);
        parent.role = "form".into();
        parent.children = vec![field("e2", " Search ", None), field("e3", "Password", None)];
        let mut refs = Refs::default();
        refs.learn(&[parent]);
        let search = refs.get(&NodeRef::from("e2")).unwrap();
        assert_eq!(search.target, Target::new("textbox", "Search"));
        assert!(!search.secret);
        assert!(refs.get(&NodeRef::from("e3")).unwrap().secret);

        let many: Vec<_> = (0..MAX_REFS)
            .map(|i| field(&format!("x{i}"), "", None))
            .collect();
        refs.learn(&many);
        assert!(refs.len() <= MAX_REFS);
        assert!(
            refs.get(&NodeRef::from(format!("x{}", MAX_REFS - 1).as_str()))
                .is_some()
        );
    }
}
