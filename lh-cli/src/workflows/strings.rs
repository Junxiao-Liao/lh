use rust_i18n::t;

pub const WORKFLOW_TITLE: &str = "workflow.title";
pub const SELECT: &str = "workflow.select";
pub const ARGS_HINT: &str = "workflow.args_hint";
pub const EMPTY: &str = "workflow.empty";
pub const STEP_SELECT: &str = "workflow.step_select";
pub const STEP_ARGUMENTS: &str = "workflow.step_arguments";
pub const SEARCH_TITLE: &str = "workflow.search_title";
pub const SEARCH_PLACEHOLDER: &str = "workflow.search_placeholder";
pub const LIST_TITLE: &str = "workflow.list_title";
pub const ARGUMENTS_TITLE: &str = "workflow.arguments_title";
pub const ARGUMENTS_PLACEHOLDER: &str = "workflow.arguments_placeholder";
pub const EMPTY_FILTERED: &str = "workflow.empty_filtered";
pub const WARNING_TITLE: &str = "workflow.warning_title";
pub const HINT_CHOOSE: &str = "workflow.hint_choose";
pub const HINT_SELECT: &str = "workflow.hint_select";
pub const HINT_CLOSE: &str = "workflow.hint_close";
pub const HINT_RUN: &str = "workflow.hint_run";
pub const HINT_BACK: &str = "workflow.hint_back";
pub const ORIGIN_PROJECT: &str = "workflow.origin_project";
pub const ORIGIN_USER: &str = "workflow.origin_user";
pub const ORIGIN_BUILTIN: &str = "workflow.origin_builtin";

pub fn select_hint() -> String {
    t!(SELECT).to_string()
}

pub fn args_hint(name: &str) -> String {
    t!(ARGS_HINT, name = name).to_string()
}

pub fn empty_message() -> String {
    t!(EMPTY).to_string()
}
