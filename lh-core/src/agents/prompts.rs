use rust_i18n::t;

use super::strings::{EXPLORE_PROMPT, GENERAL_PROMPT};

pub fn explore_prompt() -> String {
    t!(EXPLORE_PROMPT).to_string()
}

pub fn general_prompt() -> String {
    t!(GENERAL_PROMPT).to_string()
}

pub fn prompt_for(agent: &str) -> Option<String> {
    match agent {
        "explore" => Some(explore_prompt()),
        "general" => Some(general_prompt()),
        _ => None,
    }
}
