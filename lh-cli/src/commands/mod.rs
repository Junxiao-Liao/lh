mod parse;
mod registry;
pub mod strings;

pub use parse::{Invocation, parse};
pub use registry::{ArgShape, Command, find, registry};

pub fn unknown_command(name: &str) -> String {
    match name {
        "deep-research" => rust_i18n::t!(strings::DEEP_RESEARCH_IS_IN_ACPC).to_string(),
        _ => rust_i18n::t!(strings::UNKNOWN, name = name).to_string(),
    }
}
