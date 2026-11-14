/// A provider/model reference. The model part may contain further slashes, so
/// `openrouter/anthropic/claude-sonnet-4` names the OpenRouter provider and its
/// model. Availability is checked against the model catalog by the consumer.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_provider_model_reference_round_trips() {
        let reference = ModelReference::parse("openrouter/anthropic/claude-sonnet-4").unwrap();
        assert_eq!(reference.as_str(), "openrouter/anthropic/claude-sonnet-4");
    }

    #[test]
    fn a_reference_needs_two_non_empty_parts_without_whitespace() {
        for rejected in [
            "",
            "claude",
            "/model",
            "provider/",
            "a//b",
            "a b/c",
            "a/c\n",
        ] {
            assert!(
                ModelReference::parse(rejected).is_none(),
                "{rejected:?} was accepted"
            );
        }
    }
}
