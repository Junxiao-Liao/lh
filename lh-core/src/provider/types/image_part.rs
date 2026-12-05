use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePart {
    pub mime: String,
    pub bytes: Arc<[u8]>,
}
