/// One image carried by a tool result: its MIME type and encoded bytes. The
/// stored result references a spool file; the bytes load at request time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePart {
    pub mime: String,
    pub bytes: Vec<u8>,
}
