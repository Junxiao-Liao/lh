use rust_i18n::t;
use std::fmt;

#[derive(Debug)]
pub(crate) enum LuaError {
    Budget,
    Cancelled,
    Memory,
    Runtime(String),
}

impl fmt::Display for LuaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget => write!(formatter, "{}", t!(super::strings::ERROR_BUDGET)),
            Self::Cancelled => write!(formatter, "{}", t!(super::strings::ERROR_CANCELLED)),
            Self::Memory => write!(formatter, "{}", t!(super::strings::ERROR_MEMORY)),
            Self::Runtime(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for LuaError {}

impl From<mlua::Error> for LuaError {
    fn from(error: mlua::Error) -> Self {
        match error {
            mlua::Error::MemoryError(_) => Self::Memory,
            other => Self::Runtime(other.to_string()),
        }
    }
}
