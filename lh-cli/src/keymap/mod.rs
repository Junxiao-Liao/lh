//! Keybindings: the action vocabulary, binding text, the resolved keymap with
//! conflict diagnostics, and the configuration key that stores overrides.

mod action;
mod binding;
mod config_key;
mod resolver;
mod strings;

pub use action::Action;
pub use binding::{format, parse};
pub use config_key::KeymapOverridesKey;
pub use resolver::Keymap;