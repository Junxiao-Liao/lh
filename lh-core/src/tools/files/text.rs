#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Newline {
    Lf,
    Crlf,
}

/// A text file's decoded content: LF-normalized, BOM-free, with the original
/// encoding conventions kept beside it so a write restores them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileText {
    pub bom: bool,
    pub newline: Newline,
    pub text: String,
}

pub fn normalize(bytes: &[u8]) -> Option<FileText> {
    let (bom, body) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        (true, &bytes[3..])
    } else {
        (false, bytes)
    };
    let text = std::str::from_utf8(body).ok()?;
    let newline = if text.contains("\r\n") {
        Newline::Crlf
    } else {
        Newline::Lf
    };
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    Some(FileText {
        bom,
        newline,
        text: normalized,
    })
}

pub fn encode(file: &FileText, text: &str) -> Vec<u8> {
    let mut body = match file.newline {
        Newline::Lf => text.to_owned(),
        Newline::Crlf => text.replace('\n', "\r\n"),
    };
    if file.bom {
        body.insert(0, '\u{FEFF}');
    }
    body.into_bytes()
}

/// The addressable lines of a normalized text: a trailing newline ends the
/// last line rather than starting an empty one.
pub fn lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<&str> = text.split('\n').collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn crlf_and_bom_are_normalized_and_restored() {
        let bytes = "\u{FEFF}one\r\ntwo\r\n".as_bytes();
        let file = normalize(bytes).unwrap();
        assert!(file.bom);
        assert_eq!(file.newline, Newline::Crlf);
        assert_eq!(file.text, "one\ntwo\n");
        assert_eq!(encode(&file, "one\ntwo\n"), bytes);
    }

    #[test]
    fn a_lone_cr_is_a_newline_too() {
        let file = normalize(b"one\rtwo").unwrap();
        assert_eq!(file.text, "one\ntwo");
        assert_eq!(file.newline, Newline::Lf);
    }

    #[test]
    fn invalid_utf8_is_not_text() {
        assert!(normalize(b"one\xfftwo").is_none());
    }

    #[test]
    fn a_trailing_newline_does_not_add_an_empty_line() {
        assert_eq!(lines("a\nb\n"), vec!["a", "b"]);
        assert_eq!(lines("a\nb"), vec!["a", "b"]);
        assert_eq!(lines(""), Vec::<&str>::new());
        assert_eq!(lines("\n"), vec![""]);
    }

    #[test]
    fn mixed_endings_restore_as_the_dominant_crlf() {
        let file = normalize(b"one\r\ntwo\n").unwrap();
        assert_eq!(file.newline, Newline::Crlf);
        assert_eq!(encode(&file, "x\ny\n"), b"x\r\ny\r\n");
    }
}
