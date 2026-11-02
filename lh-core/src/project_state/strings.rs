pub(super) const RESOLVE_START: &str = "project_state.resolve_start";
pub(super) const INSPECT_PATH: &str = "project_state.inspect_path";
pub(super) const CREATE_DIRECTORY: &str = "project_state.create_directory";
pub(super) const WRITE_IGNORE_FILE: &str = "project_state.write_ignore_file";
pub(super) const NOT_A_DIRECTORY: &str = "project_state.not_a_directory";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[
    RESOLVE_START,
    INSPECT_PATH,
    CREATE_DIRECTORY,
    WRITE_IGNORE_FILE,
    NOT_A_DIRECTORY,
];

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
