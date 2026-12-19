mod parse;
mod registry;
pub mod strings;

pub use parse::{Invocation, parse};
pub use registry::{ArgShape, Command, find, names, registry};
