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
    format!("{:02X}{:02X}", digest[0], digest[1])
}
