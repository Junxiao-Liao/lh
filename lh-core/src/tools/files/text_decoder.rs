const REPLACEMENT: char = '\u{FFFD}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextEncoding {
    Utf8,
    Utf16LittleEndian,
    Utf16BigEndian,
}

impl TextEncoding {
    pub(super) fn split_mark(bytes: &[u8]) -> (Self, &[u8]) {
        if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
            (Self::Utf8, rest)
        } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
            (Self::Utf16LittleEndian, rest)
        } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
            (Self::Utf16BigEndian, rest)
        } else {
            (Self::Utf8, bytes)
        }
    }
}

pub(super) struct TextDecoder {
    encoding: TextEncoding,
    unfinished: Vec<u8>,
    after_carriage_return: bool,
    replaced_bytes: u64,
}

impl TextDecoder {
    pub(super) fn new(encoding: TextEncoding) -> Self {
        Self {
            encoding,
            unfinished: Vec::new(),
            after_carriage_return: false,
            replaced_bytes: 0,
        }
    }

    pub(super) fn decode(&mut self, bytes: &[u8]) -> String {
        let mut input = std::mem::take(&mut self.unfinished);
        input.extend_from_slice(bytes);
        let decoded = match self.encoding {
            TextEncoding::Utf8 => self.decode_utf8(&input),
            TextEncoding::Utf16LittleEndian => self.decode_utf16(&input, u16::from_le_bytes),
            TextEncoding::Utf16BigEndian => self.decode_utf16(&input, u16::from_be_bytes),
        };
        self.with_plain_newlines(&decoded)
    }

    pub(super) fn finish(&mut self) -> String {
        if self.unfinished.is_empty() {
            return String::new();
        }
        self.replaced_bytes += self.unfinished.len() as u64;
        self.unfinished.clear();
        REPLACEMENT.to_string()
    }

    pub(super) fn replaced_bytes(&self) -> u64 {
        self.replaced_bytes
    }

    fn decode_utf8(&mut self, input: &[u8]) -> String {
        let mut text = String::with_capacity(input.len());
        let mut chunks = input.utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            text.push_str(chunk.valid());
            let invalid = chunk.invalid();
            if invalid.is_empty() {
                continue;
            }
            let needs_more = chunks.peek().is_none()
                && std::str::from_utf8(invalid).is_err_and(|error| error.error_len().is_none());
            if needs_more {
                self.unfinished = invalid.to_vec();
            } else {
                self.replaced_bytes += invalid.len() as u64;
                text.push(REPLACEMENT);
            }
        }
        text
    }

    fn decode_utf16(&mut self, input: &[u8], unit: fn([u8; 2]) -> u16) -> String {
        let (pairs, odd_byte) = input.as_chunks::<2>();
        let (pairs, open_pair) = match pairs.split_last() {
            Some((last, before)) if (0xD800..0xDC00).contains(&unit(*last)) => {
                (before, last.as_slice())
            }
            _ => (pairs, [].as_slice()),
        };
        self.unfinished = [open_pair, odd_byte].concat();
        char::decode_utf16(pairs.iter().map(|pair| unit(*pair)))
            .map(|decoded| {
                decoded.unwrap_or_else(|_| {
                    self.replaced_bytes += 2;
                    REPLACEMENT
                })
            })
            .collect()
    }

    fn with_plain_newlines(&mut self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        let mut rest = text;
        if std::mem::take(&mut self.after_carriage_return) {
            rest = rest.strip_prefix('\n').unwrap_or(rest);
        }
        let mut plain = String::with_capacity(rest.len());
        while let Some((before, after)) = rest.split_once('\r') {
            plain.push_str(before);
            plain.push('\n');
            self.after_carriage_return = after.is_empty();
            rest = after.strip_prefix('\n').unwrap_or(after);
        }
        plain.push_str(rest);
        plain
    }
}
