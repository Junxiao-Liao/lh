use rust_i18n::t;

pub const SUBTASK_TITLE: &str = "subtask.title";
pub const AGENT_HINT: &str = "subtask.agent_hint";
pub const TASK_HINT: &str = "subtask.task_hint";
pub const DISABLED: &str = "subtask.disabled";
pub const EMPTY_TASK: &str = "subtask.empty_task";
pub const STEP_SELECT: &str = "subtask.step_select";
pub const STEP_TASK: &str = "subtask.step_task";
pub const SEARCH_TITLE: &str = "subtask.search_title";
pub const SEARCH_PLACEHOLDER: &str = "subtask.search_placeholder";
pub const LIST_TITLE: &str = "subtask.list_title";
pub const TASK_TITLE: &str = "subtask.task_title";
pub const TASK_PLACEHOLDER: &str = "subtask.task_placeholder";
pub const EMPTY_FILTERED: &str = "subtask.empty_filtered";
pub const WARNING_TITLE: &str = "subtask.warning_title";
pub const HINT_CHOOSE: &str = "subtask.hint_choose";
pub const HINT_SELECT: &str = "subtask.hint_select";
pub const HINT_CLOSE: &str = "subtask.hint_close";
pub const HINT_LAUNCH: &str = "subtask.hint_launch";
pub const HINT_BACK: &str = "subtask.hint_back";
pub const HARNESS_RUNNER: &str = "subtask.harness_runner";
pub const NO_MODEL: &str = "subtask.no_model";
pub const DISABLED_BADGE: &str = "subtask.disabled_badge";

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
