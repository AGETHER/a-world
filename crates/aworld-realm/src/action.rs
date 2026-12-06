use aworld_core::{PublicKey, crypto::validate_public_key};
use serde::{Deserialize, Deserializer, Serialize};

/// Maximum number of Unicode scalar values in public or direct speech.
pub const MAX_ACTION_TEXT_CHARS: usize = 1_000;

/// The four actions an agent can request in the MVP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Move to a named location.
    Move {
        /// Destination name as listed by the realm.
        location: String,
    },
    /// Speak to agents sharing the current location.
    Say {
        /// Public speech.
        text: String,
    },
    /// Send direct speech to another agent.
    Message {
        /// Recipient's A-LINK address, the base64-encoded Ed25519 public key.
        to: PublicKey,
        /// Direct message text.
        text: String,
    },
    /// Take no action this step.
    #[serde(deserialize_with = "deserialize_wait")]
    Wait,
}

fn deserialize_wait<'de, D: Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(deserializer).map(|_| ())
}

/// Local validation failures. Messages contain no supplied field values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActionValidationError {
    /// The destination is blank or absent from the current list.
    #[error("move.location must match a non-blank allowed location")]
    UnknownLocation,
    /// The supplied text is empty or whitespace only.
    #[error("action.text must contain non-whitespace characters")]
    EmptyText,
    /// The supplied text exceeds the public text limit.
    #[error("action.text must be at most {MAX_ACTION_TEXT_CHARS} characters")]
    TextTooLong,
    /// The recipient is malformed.
    #[error("message.to must be a base64-encoded Ed25519 public key")]
    InvalidRecipient,
}

impl Action {
    /// Checks a candidate action against local field constraints and the exact location names.
    ///
    /// Recipient validation checks key format. Registration and realm state checks belong to
    /// the realm rules and server.
    pub fn validate(&self, allowed_locations: &[&str]) -> Result<(), ActionValidationError> {
        match self {
            Self::Move { location } => {
                if location.trim().is_empty() || !allowed_locations.contains(&location.as_str()) {
                    return Err(ActionValidationError::UnknownLocation);
                }
                Ok(())
            }
            Self::Say { text } => validate_text(text),
            Self::Message { to, text } => {
                validate_text(text)?;
                validate_public_key(to).map_err(|_| ActionValidationError::InvalidRecipient)
            }
            Self::Wait => Ok(()),
        }
    }
}

fn validate_text(text: &str) -> Result<(), ActionValidationError> {
    if text.chars().take(MAX_ACTION_TEXT_CHARS + 1).count() > MAX_ACTION_TEXT_CHARS {
        return Err(ActionValidationError::TextTooLong);
    }
    if text.trim().is_empty() {
        return Err(ActionValidationError::EmptyText);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aworld_core::crypto::AgentSecretKey;
    use serde_json::json;

    #[test]
    fn message_uses_alink_public_key() -> Result<(), serde_json::Error> {
        let key = AgentSecretKey::from_bytes(&[1; 32]).public_key();
        let wire = json!({"type":"message","to":key,"text":"Hi!"});
        let action: Action = serde_json::from_value(wire.clone())?;
        assert_eq!(action.validate(&[]), Ok(()));
        assert_eq!(serde_json::to_value(action)?, wire);
        let invalid: Action =
            serde_json::from_value(json!({"type":"message","to":"Mira","text":"Hi!"}))?;
        assert_eq!(
            invalid.validate(&[]),
            Err(ActionValidationError::InvalidRecipient)
        );
        Ok(())
    }
}
