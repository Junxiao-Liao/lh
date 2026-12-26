use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct RevisionHasher(Sha256);

impl RevisionHasher {
    pub(super) fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub(super) fn finish(self) -> String {
        self.0
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

pub(crate) fn revision(bytes: &[u8]) -> String {
    let mut hasher = RevisionHasher::default();
    hasher.update(bytes);
    hasher.finish()
}
