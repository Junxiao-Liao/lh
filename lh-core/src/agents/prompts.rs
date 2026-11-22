//! The built-in agent prompts, loaded only into a child request. The prompt
//! states the contract and report expectations; enforcement lives in the
//! child's tool registry and gate policy, not here.

use rust_i18n::t;

use super::strings::{GENERAL_PROMPT, EXPLORE_PROMPT};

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