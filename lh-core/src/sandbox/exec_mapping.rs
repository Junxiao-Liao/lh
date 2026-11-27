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
