//! Helpers that keep secrets and private content out of logs (docs/SECURITY.md §4).

use std::fmt;

/// Wraps a secret (API key, database URL, private key material) so that `Debug` and
/// `Display` never print it. Use [`Redacted::expose`] only where the value is needed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// Wraps `value`.
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Returns the secret. Never pass the result to a log macro.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Log-safe stand-in for a message body: prints only its length.
///
/// Rule: log message bodies at `info` and above only through this type; the raw text may be
/// logged at `trace` level only.
#[derive(Clone, Copy)]
pub struct BodySummary<'a>(pub &'a str);

impl fmt::Display for BodySummary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} chars>", self.0.chars().count())
    }
}

impl fmt::Debug for BodySummary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::{BodySummary, Redacted};

    #[test]
    fn redacted_hides_value_in_debug_and_display() {
        let key = Redacted::new("sk-live-123456".to_owned());
        assert_eq!(format!("{key:?}"), "<redacted>");
        assert_eq!(format!("{key}"), "<redacted>");
        assert_eq!(key.expose(), "sk-live-123456");
    }

    #[test]
    fn redacted_inside_a_struct_stays_hidden() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Settings {
            api_key: Redacted<String>,
        }
        let s = Settings {
            api_key: "sk-secret".to_owned().into(),
        };
        assert!(!format!("{s:?}").contains("sk-secret"));
    }

    #[test]
    fn body_summary_shows_only_length() {
        let text = "my private memory: öz";
        let shown = format!("{}", BodySummary(text));
        assert_eq!(shown, "<21 chars>");
        assert!(!shown.contains("private"));
    }
}
