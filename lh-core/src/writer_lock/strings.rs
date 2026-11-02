pub(super) const BUSY: &str = "writer_lock.busy";
pub(super) const IO: &str = "writer_lock.io";
pub(super) const OPERATION_OPEN_LOCK: &str = "writer_lock.operation.open_lock";
pub(super) const OPERATION_LOCK: &str = "writer_lock.operation.lock";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[BUSY, IO, OPERATION_OPEN_LOCK, OPERATION_LOCK];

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
