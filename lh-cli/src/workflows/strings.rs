use rust_i18n::t;

pub const TITLE: &str = "workflow.title";
pub const SELECT: &str = "workflow.select";
pub const ARGS_HINT: &str = "workflow.args_hint";
pub const EMPTY: &str = "workflow.empty";


pub fn title() -> String {
    t!(TITLE).to_string()
}

pub fn select_hint() -> String {
    t!(SELECT).to_string()
}

pub fn args_hint(name: &str) -> String {
    t!(ARGS_HINT, name = name).to_string()
}

pub fn empty_message() -> String {
    t!(EMPTY).to_string()
}