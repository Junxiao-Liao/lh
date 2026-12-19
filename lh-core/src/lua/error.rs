use std::fmt;

#[derive(Debug)]
pub enum LuaError {
    Budget,
    Cancelled,
    Memory,
    Runtime(String),
}

impl fmt::Display for LuaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget => write!(formatter, "the script exceeded its instruction budget"),
            Self::Cancelled => write!(formatter, "the script was cancelled"),
            Self::Memory => write!(formatter, "the script exceeded its memory limit"),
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
