use crate::tools::RawExit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KillReason {
    Timeout { seconds: u64 },
    Interrupt,
}

pub(super) fn outcome(
    exit_code: Option<i32>,
    killed: Option<KillReason>,
    started: bool,
) -> RawExit {
    match killed {
        Some(KillReason::Timeout { seconds }) => RawExit::TimedOut { seconds },
        Some(KillReason::Interrupt) => RawExit::Interrupted { started },
        None => match exit_code {
            Some(code) => RawExit::Exited { code },
            None => RawExit::Unobserved,
        },
    }
}
