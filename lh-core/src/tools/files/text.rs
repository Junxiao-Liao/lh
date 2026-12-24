#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Newline {
    Lf,
    Crlf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileText {
    pub bom: bool,
    pub newline: Newline,
    pub text: String,
}

pub(crate) fn normalize(bytes: &[u8]) -> Option<FileText> {
    let (bom, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (true, rest),
        None => (false, bytes),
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

pub(crate) fn encode(file: &FileText, text: &str) -> Vec<u8> {
    let mut body = match file.newline {
        Newline::Lf => text.to_owned(),
        Newline::Crlf => text.replace('\n', "\r\n"),
    };
    if file.bom {
        body.insert(0, '\u{FEFF}');
    }
    body.into_bytes()
}

pub(crate) fn lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<&str> = text.split('\n').collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}
