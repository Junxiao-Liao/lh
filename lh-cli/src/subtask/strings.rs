use rust_i18n::t;

pub const TITLE: &str = "subtask.title";
pub const AGENT_HINT: &str = "subtask.agent_hint";
pub const TASK_HINT: &str = "subtask.task_hint";
pub const DISABLED: &str = "subtask.disabled";
pub const EMPTY_TASK: &str = "subtask.empty_task";


pub fn title() -> String {
    t!(TITLE).to_string()
}

pub fn agent_hint() -> String {
    t!(AGENT_HINT).to_string()
}

pub fn task_hint(agent: &str) -> String {
    t!(TASK_HINT, agent = agent).to_string()
}

pub fn disabled_message(agent: &str) -> String {
    t!(DISABLED, agent = agent).to_string()
}

pub fn empty_task_message() -> String {
    t!(EMPTY_TASK).to_string()
}