const TAG_DIGITS: usize = 4;

pub(crate) fn tag(revision: &str) -> String {
    revision
        .chars()
        .take(TAG_DIGITS)
        .collect::<String>()
        .to_uppercase()
}
