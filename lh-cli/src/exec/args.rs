use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecOutputMode {
    Text,
    Json,
    Jsonl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecOptions {
    pub output: ExecOutputMode,
    pub session: Option<String>,
    pub allow_mutations: bool,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub explicit_extensions: Vec<PathBuf>,
    pub quiet: bool,
    pub cpu_profile: Option<std::time::Duration>,
}

pub mod exit_code {
    pub const SUCCESS: i32 = 0;
    pub const FAILURE: i32 = 1;
    pub const INVALID: i32 = 2;
    pub const NEEDS_ACTION: i32 = 3;
    pub const INTERRUPTED: i32 = 4;
}
