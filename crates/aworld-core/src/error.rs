//! Shared error types.

/// A value failed validation.
///
/// `field` is a dotted path such as `budgets.calls_per_hour`, so messages always name the
/// offending field. `reason` must never contain secret values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid `{field}`: {reason}")]
pub struct ValidationError {
    /// Dotted path of the invalid field.
    pub field: String,
    /// Human-readable reason, without secret values.
    pub reason: String,
}

impl ValidationError {
    /// Creates a validation error for `field`.
    pub fn new(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ValidationError;

    #[test]
    fn message_names_the_field() {
        let err = ValidationError::new("budgets.calls_per_hour", "must be greater than 0");
        assert_eq!(
            err.to_string(),
            "invalid `budgets.calls_per_hour`: must be greater than 0"
        );
    }
}
