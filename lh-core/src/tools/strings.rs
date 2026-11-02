pub(super) const HEADER: &str = "tools.header";
pub(super) const EXIT_SUFFIX: &str = "tools.exit_suffix";
pub(super) const EXECUTION_COMPLETED: &str = "tools.execution.completed";
pub(super) const EXECUTION_RUNNING: &str = "tools.execution.running";
pub(super) const EXECUTION_REJECTED: &str = "tools.execution.rejected";
pub(super) const EXECUTION_FAILED: &str = "tools.execution.failed";
pub(super) const EXECUTION_UNKNOWN: &str = "tools.execution.unknown";
pub(super) const EFFECT_NONE: &str = "tools.effect.none";
pub(super) const EFFECT_COMMITTED: &str = "tools.effect.committed";
pub(super) const EFFECT_PARTIAL: &str = "tools.effect.partial";
pub(super) const EFFECT_POSSIBLE: &str = "tools.effect.possible";
pub(super) const EFFECT_UNKNOWN: &str = "tools.effect.unknown";
pub(super) const OMISSION_LINES: &str = "tools.omission.lines";
pub(super) const OMISSION_BYTES: &str = "tools.omission.bytes";
pub(super) const FULL_OUTPUT: &str = "tools.full_output";
pub(super) const FOOTER: &str = "tools.footer";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[
    HEADER,
    EXIT_SUFFIX,
    EXECUTION_COMPLETED,
    EXECUTION_RUNNING,
    EXECUTION_REJECTED,
    EXECUTION_FAILED,
    EXECUTION_UNKNOWN,
    EFFECT_NONE,
    EFFECT_COMMITTED,
    EFFECT_PARTIAL,
    EFFECT_POSSIBLE,
    EFFECT_UNKNOWN,
    OMISSION_LINES,
    OMISSION_BYTES,
    FULL_OUTPUT,
    FOOTER,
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
