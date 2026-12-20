use rust_i18n::t;

pub const DYNAMIC_WORKFLOW_TITLE: &str = "dynamic_workflow.title";
pub const SELECT: &str = "dynamic_workflow.select";
pub const ARGS_HINT: &str = "dynamic_workflow.args_hint";
pub const EMPTY: &str = "dynamic_workflow.empty";
pub const STEP_SELECT: &str = "dynamic_workflow.step_select";
pub const STEP_ARGUMENTS: &str = "dynamic_workflow.step_arguments";
pub const SEARCH_TITLE: &str = "dynamic_workflow.search_title";
pub const SEARCH_PLACEHOLDER: &str = "dynamic_workflow.search_placeholder";
pub const LIST_TITLE: &str = "dynamic_workflow.list_title";
pub const ARGUMENTS_TITLE: &str = "dynamic_workflow.arguments_title";
pub const ARGUMENTS_PLACEHOLDER: &str = "dynamic_workflow.arguments_placeholder";
pub const EMPTY_FILTERED: &str = "dynamic_workflow.empty_filtered";
pub const WARNING_TITLE: &str = "dynamic_workflow.warning_title";
pub const HINT_CHOOSE: &str = "dynamic_workflow.hint_choose";
pub const HINT_SELECT: &str = "dynamic_workflow.hint_select";
pub const HINT_CLOSE: &str = "dynamic_workflow.hint_close";
pub const HINT_RUN: &str = "dynamic_workflow.hint_run";
pub const HINT_BACK: &str = "dynamic_workflow.hint_back";
pub const ORIGIN_PROJECT: &str = "dynamic_workflow.origin_project";
pub const ORIGIN_USER: &str = "dynamic_workflow.origin_user";
pub const ORIGIN_BUILTIN: &str = "dynamic_workflow.origin_builtin";

pub fn select_hint() -> String {
    t!(SELECT).to_string()
}

pub fn args_hint(name: &str) -> String {
    t!(ARGS_HINT, name = name).to_string()
}

pub fn empty_message() -> String {
    t!(EMPTY).to_string()
}
