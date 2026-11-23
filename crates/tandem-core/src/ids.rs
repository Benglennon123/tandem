//! Typed identifiers. Each is a UUID newtype so IDs of different kinds cannot be mixed up.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
            schemars::JsonSchema,
        )]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Creates a new random identifier.
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Returns the underlying UUID.
            #[must_use]
            pub fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl From<Uuid> for $name {
            fn from(id: Uuid) -> Self {
                Self(id)
            }
        }
    };
}

define_id!(
    /// An agent connected to the broker. One per MCP connection.
    AgentId
);
define_id!(
    /// A tab, in either engine. Stable across escalation from the light engine to CEF.
    TabId
);
define_id!(
    /// A cookie and storage profile shared between engines.
    SessionId
);
define_id!(
    /// One entry in an agent's action log.
    ActionId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_round_trip_through_json() {
        let a = TabId::new();
        let b = TabId::new();
        assert_ne!(a, b);

        let json = serde_json::to_string(&a).unwrap();
        let back: TabId = serde_json::from_str(&json).unwrap();
        assert_eq!(a, back);
    }
}
