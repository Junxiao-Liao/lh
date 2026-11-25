#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePart {
    pub mime: String,
    pub bytes: Vec<u8>,
}
