use sha2::{Digest, Sha256};

pub(crate) fn tag(text: &str) -> String {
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
    let first = digest.first().copied().unwrap_or(0);
    let second = digest.get(1).copied().unwrap_or(0);
    format!("{first:02X}{second:02X}")
}
