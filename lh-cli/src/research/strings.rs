pub const RESEARCH_TITLE: &str = "research.title";
pub const STEP_DEPTH: &str = "research.step_depth";
pub const STEP_QUESTION: &str = "research.step_question";
pub const DEPTHS_TITLE: &str = "research.depths_title";
pub const QUESTION_TITLE: &str = "research.question_title";
pub const QUESTION_PLACEHOLDER: &str = "research.question_placeholder";
pub const WARNING_TITLE: &str = "research.warning_title";
pub const HINT_CHOOSE: &str = "research.hint_choose";
pub const HINT_SELECT: &str = "research.hint_select";
pub const HINT_CLOSE: &str = "research.hint_close";
pub const HINT_START: &str = "research.hint_start";
pub const HINT_BACK: &str = "research.hint_back";
pub const ROUNDS_TOKENS: &str = "research.rounds_tokens";

pub fn select_depth_hint() -> String {
    rust_i18n::t!("research.select_depth").to_string()
}

pub fn question_hint(depth: &str) -> String {
    rust_i18n::t!("research.question_hint", depth = depth).to_string()
}

pub fn empty_question() -> String {
    rust_i18n::t!("research.empty_question").to_string()
}

pub fn depth_label(depth: lh_core::ResearchDepth) -> String {
    let profile = lh_core::DepthProfile::for_depth(depth);
    format!(
        "{} ({}, up to {} rounds, {} tokens)",
        depth.as_str(),
        profile.output_shape,
        profile.max_rounds,
        profile.token_budget
    )
}
pub(super) const NO_WEB_TOOLS: &str = "research.no_web_tools";
