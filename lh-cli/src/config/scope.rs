use lh_core::api::config::WriteScope;
use rust_i18n::t;

use super::strings::SCOPE_REQUIRED;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeChoice {
    Remembered,
    Project,
    Global,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopeRequired;

impl std::fmt::Display for ScopeRequired {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", t!(SCOPE_REQUIRED))
    }
}

impl std::error::Error for ScopeRequired {}

#[derive(Clone, Debug, Default)]
pub struct ScopePolicy {
    remembered: Option<WriteScope>,
}

impl ScopePolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn remembered(&self) -> Option<WriteScope> {
        self.remembered
    }

    pub fn resolve(&mut self, choice: ScopeChoice) -> Result<WriteScope, ScopeRequired> {
        let scope = match choice {
            ScopeChoice::Project => WriteScope::Project,
            ScopeChoice::Global => WriteScope::Global,
            ScopeChoice::Remembered => self.remembered.ok_or(ScopeRequired)?,
        };
        self.remembered = Some(scope);
        Ok(scope)
    }
}
