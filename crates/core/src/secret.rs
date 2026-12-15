//! Secret wrapper that prevents accidental logging or serialization and zeroes memory on drop.

use std::fmt;
use zeroize::Zeroizing;

/// A sensitive string (such as an API key) held in memory.
///
/// Intentionally does NOT implement `Display` or `serde::Serialize`, and its
/// `Debug` implementation always renders `"[REDACTED]"`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// Wrap a plaintext secret string.
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// Expose the raw secret string only at the point of use (e.g., signing an HTTP header).
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    /// Returns `true` if the secret is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Replace any occurrence of non-empty secrets in `text` with `"[REDACTED]"`.
///
/// Longer secrets are replaced first so that a shorter prefix secret cannot
/// leave a partial suffix unredacted.
pub fn redact_secrets(text: &str, secrets: &[&Secret]) -> String {
    let mut ordered: Vec<&str> = secrets
        .iter()
        .map(|s| s.expose())
        .filter(|s| !s.is_empty())
        .collect();
    ordered.sort_by_key(|s| std::cmp::Reverse(s.len()));

    let mut out = text.to_owned();
    for s in ordered {
        if out.contains(s) {
            out = out.replace(s, "[REDACTED]");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_leaks_secret() {
        let s = Secret::new("sk-very-secret-value-12345");
        let formatted = format!("{s:?}");
        assert_eq!(formatted, "[REDACTED]");
        assert!(!formatted.contains("sk-very"));
    }

    #[test]
    fn redact_secrets_replaces_all_occurrences_longest_first() {
        let short = Secret::new("abc");
        let long = Secret::new("abcdef");
        let empty = Secret::new("");
        let msg = "token=abcdef and backup=abc failed";
        let redacted = redact_secrets(msg, &[&empty, &short, &long]);
        assert_eq!(redacted, "token=[REDACTED] and backup=[REDACTED] failed");
        assert!(!redacted.contains("abc"));
        assert!(!redacted.contains("def"));
    }
}
