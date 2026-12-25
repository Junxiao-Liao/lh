#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOutcome {
    Completed,
    Exited { code: i32 },
    TimedOut { seconds: u64 },
    Signaled { signal: i32 },
    Running,
    Failed,
    Rejected,
    Interrupted,
    Unknown,
}

impl ToolOutcome {
    pub fn succeeded(self) -> bool {
        matches!(self, Self::Completed | Self::Exited { code: 0 })
    }

    pub fn exit_code(self) -> Option<i32> {
        match self {
            Self::Exited { code } => Some(code),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed | Self::Exited { .. } => "completed",
            Self::Running => "running",
            Self::Failed | Self::TimedOut { .. } => "failed",
            Self::Rejected => "rejected",
            Self::Interrupted => "interrupted",
            Self::Signaled { .. } | Self::Unknown => "unknown",
        }
    }
}
