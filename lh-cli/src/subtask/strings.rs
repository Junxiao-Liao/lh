use rust_i18n::t;

pub(super) const SUBTASK_TITLE: &str = "subtask.title";
pub(super) const AGENT_HINT: &str = "subtask.agent_hint";
pub(super) const TASK_HINT: &str = "subtask.task_hint";
pub(super) const DISABLED: &str = "subtask.disabled";
pub(super) const EMPTY_TASK: &str = "subtask.empty_task";
pub(super) const STEP_SELECT: &str = "subtask.step_select";
pub(super) const STEP_TASK: &str = "subtask.step_task";
pub(super) const SEARCH_TITLE: &str = "subtask.search_title";
pub(super) const SEARCH_PLACEHOLDER: &str = "subtask.search_placeholder";
pub(super) const LIST_TITLE: &str = "subtask.list_title";
pub(super) const TASK_TITLE: &str = "subtask.task_title";
pub(super) const TASK_PLACEHOLDER: &str = "subtask.task_placeholder";
pub(super) const EMPTY_FILTERED: &str = "subtask.empty_filtered";
pub(super) const WARNING_TITLE: &str = "subtask.warning_title";
pub(super) const HINT_CHOOSE: &str = "subtask.hint_choose";
pub(super) const HINT_SELECT: &str = "subtask.hint_select";
pub(super) const HINT_CLOSE: &str = "subtask.hint_close";
pub(super) const HINT_LAUNCH: &str = "subtask.hint_launch";
pub(super) const HINT_BACK: &str = "subtask.hint_back";
pub(super) const NO_MODEL: &str = "subtask.no_model";
pub(super) const DISABLED_BADGE: &str = "subtask.disabled_badge";

pub(super) fn agent_hint() -> String {
    t!(AGENT_HINT).to_string()
}

pub(super) fn task_hint(agent: &str) -> String {
    t!(TASK_HINT, agent = agent).to_string()
}

pub(super) fn disabled_message(agent: &str) -> String {
    t!(DISABLED, agent = agent).to_string()
}

pub(super) fn empty_task_message() -> String {
    t!(EMPTY_TASK).to_string()
}
