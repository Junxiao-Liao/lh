pub(super) const FAILED: &str = "provider.failed";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[FAILED];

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
