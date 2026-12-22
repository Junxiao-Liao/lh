use crate::prompts::prompt_text;

const EXPLORE_PROMPT: &str = include_str!("../../prompts/agents/explore.md");
const GENERAL_PROMPT: &str = include_str!("../../prompts/agents/general.md");

pub fn explore_prompt() -> String {
    prompt_text(EXPLORE_PROMPT).to_owned()
}

pub fn general_prompt() -> String {
    prompt_text(GENERAL_PROMPT).to_owned()
}

pub fn prompt_for(agent: &str) -> Option<String> {
    match agent {
        "explore" => Some(explore_prompt()),
        "general" => Some(general_prompt()),
        _ => None,
    }
}
