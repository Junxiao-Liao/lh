#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelReference(String);

impl ModelReference {
    pub fn parse(text: &str) -> Option<Self> {
        let has_parts =
            text.split('/').count() >= 2 && text.split('/').all(|part| !part.is_empty());
        let clean = !text
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());
        (has_parts && clean).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
