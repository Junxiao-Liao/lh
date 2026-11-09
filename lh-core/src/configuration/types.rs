use super::{key::ConfigurationKey, value::ConfigurationValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WriteScope {
    Project,
    Global,
}

impl WriteScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Global => "global",
        }
    }
}

/// Where the next write goes. `Remembered` reuses the scope chosen by the first
/// write in the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeChoice {
    Remembered,
    Project,
    Global,
}

impl ScopeChoice {
    pub(crate) fn scope(self) -> Option<WriteScope> {
        match self {
            Self::Remembered => None,
            Self::Project => Some(WriteScope::Project),
            Self::Global => Some(WriteScope::Global),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConfigurationEntry {
    pub(crate) key: ConfigurationKey,
    pub(crate) value: ConfigurationValue,
}
