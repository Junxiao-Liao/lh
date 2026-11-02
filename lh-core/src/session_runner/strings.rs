pub(super) const BUSY: &str = "session_runner.busy";
pub(super) const EMPTY_INPUT: &str = "session_runner.empty_input";
pub(super) const PAYLOAD_ENCODE: &str = "session_runner.payload_encode";
pub(super) const INVALID_TRANSCRIPT: &str = "session_runner.invalid_transcript";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[BUSY, EMPTY_INPUT, PAYLOAD_ENCODE, INVALID_TRANSCRIPT];

#[cfg(test)]
mod tests {
    use super::*;
    use rust_i18n::t;

    #[test]
    fn every_key_resolves() {
        for &key in ALL {
            assert_ne!(&*t!(key), key, "catalog has no entry for {key}");
        }
    }
}
