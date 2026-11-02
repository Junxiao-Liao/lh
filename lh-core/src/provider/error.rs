use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::FAILED;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError {
    pub message: String,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", t!(FAILED, message = self.message.as_str()))
    }
}

impl Error for ProviderError {}
