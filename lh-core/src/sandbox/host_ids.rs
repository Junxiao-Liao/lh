use std::os::unix::fs::MetadataExt;

pub(super) fn current_uid_gid() -> (u32, u32) {
    match std::fs::metadata("/proc/self") {
        Ok(meta) => (meta.uid(), meta.gid()),
        Err(_) => (1000, 1000),
    }
}
