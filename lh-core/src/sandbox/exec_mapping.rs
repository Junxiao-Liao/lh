use crate::tools::RawExit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillReason {
    Timeout { seconds: u64 },
    Interrupt,
}

pub fn outcome(
    exit_code: Option<i32>,
    killed: Option<KillReason>,
    vm_died: bool,
    started: bool,
) -> RawExit {
    if vm_died {
        return RawExit::Unobserved;
    }
    match killed {
        Some(KillReason::Timeout { seconds }) => RawExit::TimedOut { seconds },
        Some(KillReason::Interrupt) => RawExit::Interrupted { started },
        None => match exit_code {
            Some(code) => RawExit::Exited { code },
            None => RawExit::Unobserved,
        },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_clean_exit_reports_its_code() {
        assert!(matches!(
            outcome(Some(3), None, false, true),
            RawExit::Exited { code: 3 }
        ));
    }

    #[test]
    fn a_timeout_or_interrupt_we_issued_overrides_the_observed_code() {
        assert!(matches!(
            outcome(Some(137), Some(KillReason::Timeout { seconds: 5 }), false, true),
            RawExit::TimedOut { seconds: 5 }
        ));
        assert!(matches!(
            outcome(None, Some(KillReason::Interrupt), false, true),
            RawExit::Interrupted { started: true }
        ));
    }

    #[test]
    fn a_vm_death_is_unknown_even_if_a_code_was_seen() {
        assert!(matches!(outcome(Some(0), None, true, true), RawExit::Unobserved));
        assert!(matches!(
            outcome(None, Some(KillReason::Interrupt), true, true),
            RawExit::Unobserved
        ));
    }

    #[test]
    fn no_exit_and_no_kill_is_unobserved() {
        assert!(matches!(outcome(None, None, false, true), RawExit::Unobserved));
    }
}