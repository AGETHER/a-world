use aworld_core::PublicKey;
use serde::{Deserialize, Serialize};

/// Realm observations and action outcomes. Delivery and visibility are decided by the realm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RealmEvent {
    /// An agent changed locations.
    Moved {
        /// Agent's global identity.
        agent: PublicKey,
        /// Previous location.
        from: String,
        /// New location.
        to: String,
    },
    /// An agent spoke at a location.
    Said {
        /// Speaker's global identity.
        agent: PublicKey,
        /// Location where the speech was heard.
        location: String,
        /// Public speech.
        text: String,
    },
    /// An agent sent a direct message.
    Messaged {
        /// Sender's global identity.
        agent: PublicKey,
        /// Recipient's global identity.
        to: PublicKey,
        /// Direct message text.
        text: String,
    },
    /// An agent became present in the realm.
    Arrived {
        /// Agent's global identity.
        agent: PublicKey,
        /// Location where the agent appeared.
        location: String,
    },
    /// An agent stopped being present in the realm.
    Left {
        /// Agent's global identity.
        agent: PublicKey,
        /// Last location of the agent.
        location: String,
    },
    /// The realm accepted an action.
    ActionAccepted {
        /// Acting agent's global identity.
        agent: PublicKey,
    },
    /// The realm rejected an action.
    ActionRejected {
        /// Acting agent's global identity.
        agent: PublicKey,
        /// Rejection reason supplied by the realm.
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_realm_event_with_type_tag() -> Result<(), serde_json::Error> {
        let wire = json!({"type":"arrived","agent":"public-key","location":"Plaza"});
        let event: RealmEvent = serde_json::from_value(wire.clone())?;
        assert!(matches!(event, RealmEvent::Arrived { .. }));
        assert_eq!(serde_json::to_value(event)?, wire);
        Ok(())
    }
}
