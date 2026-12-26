mod parse;
mod registry;
pub mod strings;

pub use parse::{Invocation, parse};
pub use registry::{ArgShape, Command, find, full_name, registry};

pub fn moved_command(name: &str) -> Option<String> {
    (name == "deep-research").then(|| rust_i18n::t!(strings::DEEP_RESEARCH_IS_IN_ACPC).to_string())
}

pub fn unknown_command(name: &str) -> String {
    moved_command(name).unwrap_or_else(|| rust_i18n::t!(strings::UNKNOWN, name = name).to_string())
}
