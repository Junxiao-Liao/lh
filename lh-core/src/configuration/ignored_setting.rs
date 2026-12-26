use std::fmt;

use rust_i18n::t;

use super::{
    strings::{REPLACED_SETTING, UNKNOWN_SETTING, UNREADABLE_SETTING},
    types::WriteScope,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoredSetting {
    pub scope: WriteScope,
    pub key: String,
    pub stored: String,
    pub reason: IgnoredReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IgnoredReason {
    Unknown,
    Unreadable { used: Option<String> },
}

impl fmt::Display for IgnoredSetting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = self.key.as_str();
        match &self.reason {
            IgnoredReason::Unknown => write!(f, "{}", t!(UNKNOWN_SETTING, key = key)),
            IgnoredReason::Unreadable { used: None } => {
                write!(f, "{}", t!(UNREADABLE_SETTING, key = key))
            }
            IgnoredReason::Unreadable { used: Some(used) } => write!(
                f,
                "{}",
                t!(REPLACED_SETTING, key = key, used = used.as_str())
            ),
        }
    }
}
