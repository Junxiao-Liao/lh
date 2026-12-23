use rust_i18n::t;

pub(super) const DYNAMIC_WORKFLOW_TITLE: &str = "dynamic_workflow.title";
pub(super) const SELECT: &str = "dynamic_workflow.select";
pub(super) const ARGS_HINT: &str = "dynamic_workflow.args_hint";
pub(super) const EMPTY: &str = "dynamic_workflow.empty";
pub(super) const STEP_SELECT: &str = "dynamic_workflow.step_select";
pub(super) const STEP_ARGUMENTS: &str = "dynamic_workflow.step_arguments";
pub(super) const SEARCH_TITLE: &str = "dynamic_workflow.search_title";
pub(super) const SEARCH_PLACEHOLDER: &str = "dynamic_workflow.search_placeholder";
pub(super) const LIST_TITLE: &str = "dynamic_workflow.list_title";
pub(super) const ARGUMENTS_TITLE: &str = "dynamic_workflow.arguments_title";
pub(super) const ARGUMENTS_PLACEHOLDER: &str = "dynamic_workflow.arguments_placeholder";
pub(super) const EMPTY_FILTERED: &str = "dynamic_workflow.empty_filtered";
pub(super) const WARNING_TITLE: &str = "dynamic_workflow.warning_title";
pub(super) const HINT_CHOOSE: &str = "dynamic_workflow.hint_choose";
pub(super) const HINT_SELECT: &str = "dynamic_workflow.hint_select";
pub(super) const HINT_CLOSE: &str = "dynamic_workflow.hint_close";
pub(super) const HINT_RUN: &str = "dynamic_workflow.hint_run";
pub(super) const HINT_BACK: &str = "dynamic_workflow.hint_back";
pub(super) const ORIGIN_PROJECT: &str = "dynamic_workflow.origin_project";
pub(super) const ORIGIN_USER: &str = "dynamic_workflow.origin_user";
pub(super) const ORIGIN_BUILTIN: &str = "dynamic_workflow.origin_builtin";

pub(super) fn select_hint() -> String {
    t!(SELECT).to_string()
}

pub(super) fn args_hint(name: &str) -> String {
    t!(ARGS_HINT, name = name).to_string()
}

pub(super) fn empty_message() -> String {
    t!(EMPTY).to_string()
}
