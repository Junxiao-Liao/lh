use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use super::{
    kind::{ImageFormat, image_format},
    reading::{MAX_FILE_BYTES, ReadFailure},
    revision::RevisionHasher,
    served_lines::{LineCollector, LineRange, ServedLines},
    text_decoder::{TextDecoder, TextEncoding},
};

const CHUNK_BYTES: u64 = 256 * 1024;

pub(crate) enum ScannedFile {
    Image(ImageFormat),
    Binary { revision: String, bytes: u64 },
    Text(ScannedText),
}

pub(crate) struct ScannedText {
    pub revision: String,
    pub encoding: TextEncoding,
    pub replaced_bytes: u64,
    pub served: ServedLines,
}

pub(super) fn scan(path: &Path, range: LineRange) -> Result<ScannedFile, ReadFailure> {
    let mut file = File::open(path).map_err(ReadFailure::Io)?;
    ReadFailure::check_size(
        file.metadata().map_err(ReadFailure::Io)?.len(),
        MAX_FILE_BYTES,
    )?;
    let mut chunk = next_chunk(&mut file).map_err(ReadFailure::Io)?;
    if let Some(format) = image_format(&chunk) {
        return Ok(ScannedFile::Image(format));
    }
    let mut hasher = RevisionHasher::default();
    let (encoding, mut content) = TextEncoding::split_mark(&chunk);
    let mut text = Some((TextDecoder::new(encoding), LineCollector::new(range)));
    let mut bytes = 0u64;
    loop {
        hasher.update(&chunk);
        bytes += chunk.len() as u64;
        ReadFailure::check_size(bytes, MAX_FILE_BYTES)?;
        text = text.and_then(|(mut decoder, mut lines)| {
            let decoded = decoder.decode(content);
            lines.push(&decoded);
            (!decoded.contains('\0')).then_some((decoder, lines))
        });
        if chunk.is_empty() {
            break;
        }
        chunk = next_chunk(&mut file).map_err(ReadFailure::Io)?;
        content = &chunk;
    }
    let revision = hasher.finish();
    let Some((mut decoder, mut lines)) = text else {
        return Ok(ScannedFile::Binary { revision, bytes });
    };
    lines.push(&decoder.finish());
    Ok(ScannedFile::Text(ScannedText {
        revision,
        encoding,
        replaced_bytes: decoder.replaced_bytes(),
        served: lines.finish(),
    }))
}

fn next_chunk(file: &mut File) -> io::Result<Vec<u8>> {
    let mut chunk = Vec::new();
    file.take(CHUNK_BYTES).read_to_end(&mut chunk)?;
    Ok(chunk)
}
