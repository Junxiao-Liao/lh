//! The bytecode cache key: a hash of the full extension source (which includes
//! the preludes) and the compiler fingerprint, so a source edit, a prelude
//! change or a compiler upgrade each invalidate the cached bytecode.

use sha2::{Digest, Sha256};

pub fn cache_file_name(source: &str, compiler_fingerprint: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update(compiler_fingerprint.as_bytes());
    let hash = hasher.finalize();
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{hex}.bc")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_changes_with_source_and_compiler() {
        let base = cache_file_name("source", "compiler-a");
        assert_eq!(base, cache_file_name("source", "compiler-a"));
        assert_ne!(base, cache_file_name("other", "compiler-a"));
        assert_ne!(base, cache_file_name("source", "compiler-b"));
        assert!(base.ends_with(".bc"));
    }
}
