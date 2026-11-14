//! Reads and writes cached extension bytecode under the project's regenerable
//! cache directory. The harness may delete this directory at any time.

use std::{fs, path::Path};

pub fn read(cache_directory: &Path, file_name: &str) -> Option<Vec<u8>> {
    fs::read(cache_directory.join(file_name)).ok()
}

pub fn write(cache_directory: &Path, file_name: &str, bytecode: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(cache_directory)?;
    fs::write(cache_directory.join(file_name), bytecode)
}
