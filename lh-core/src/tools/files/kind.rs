#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    WebP,
    Bmp,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
            Self::Bmp => "image/bmp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Text,
    Image(ImageFormat),
    Binary,
}

/// Magic bytes first, then UTF-8 validity: an image is recognized even with a
/// wrong extension, and replacement-character text never passes as text.
pub fn sniff(bytes: &[u8]) -> FileKind {
    if let Some(format) = image_format(bytes) {
        return FileKind::Image(format);
    }
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        return FileKind::Binary;
    }
    FileKind::Text
}

fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes[8..12] == *b"WEBP" {
        return Some(ImageFormat::WebP);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn magic_bytes_recognize_images_without_extensions() {
        assert_eq!(
            sniff(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]),
            FileKind::Image(ImageFormat::Png)
        );
        assert_eq!(
            sniff(&[0xFF, 0xD8, 0xFF, 0xE0]),
            FileKind::Image(ImageFormat::Jpeg)
        );
        assert_eq!(sniff(b"GIF89a...."), FileKind::Image(ImageFormat::Gif));
        let mut webp = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
        webp.extend_from_slice(b"VP8 ");
        assert_eq!(sniff(&webp), FileKind::Image(ImageFormat::WebP));
        assert_eq!(sniff(b"BM\x00\x00"), FileKind::Image(ImageFormat::Bmp));
    }

    #[test]
    fn nul_bytes_and_invalid_utf8_are_binary() {
        assert_eq!(sniff(b"one\0two"), FileKind::Binary);
        assert_eq!(sniff(b"one\xfftwo"), FileKind::Binary);
    }

    #[test]
    fn plain_utf8_is_text() {
        assert_eq!(sniff(b"hello\n"), FileKind::Text);
        assert_eq!(sniff(b""), FileKind::Text);
    }
}
