use sha2::{Digest, Sha256};

/// The whole-file snapshot tag: SHA-256 of the text with trailing spaces,
/// tabs and carriage returns stripped per line, as the first four uppercase
/// hex characters. Collisions are resolved by full-text comparison.
pub fn tag(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (core, newline) = match line.strip_suffix('\n') {
            Some(core) => (core, "\n"),
            None => (line, ""),
        };
        normalized.push_str(core.trim_end_matches([' ', '\t', '\r']));
        normalized.push_str(newline);
    }
    let digest = Sha256::digest(normalized.as_bytes());
    format!("{:02X}{:02X}", digest[0], digest[1])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn trailing_whitespace_does_not_change_the_tag() {
        assert_eq!(tag("hello \t\r\nworld\n"), tag("hello\nworld\n"));
        assert_ne!(tag("hello\n"), tag("world\n"));
    }

    #[test]
    fn the_tag_is_four_uppercase_hex_characters() {
        let value = tag("hello\n");
        assert_eq!(value.len(), 4);
        assert!(
            value
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        );
    }

    #[test]
    fn interior_whitespace_is_significant() {
        assert_ne!(tag("a b\n"), tag("a  b\n"));
    }
}
