pub const DEEP_RESEARCH_TITLE: &str = "deep_research.title";
pub const STEP_DEPTH: &str = "deep_research.step_depth";
pub const STEP_QUESTION: &str = "deep_research.step_question";
pub const DEPTHS_TITLE: &str = "deep_research.depths_title";
pub const QUESTION_TITLE: &str = "deep_research.question_title";
pub const QUESTION_PLACEHOLDER: &str = "deep_research.question_placeholder";
pub const WARNING_TITLE: &str = "deep_research.warning_title";
pub const HINT_CHOOSE: &str = "deep_research.hint_choose";
pub const HINT_SELECT: &str = "deep_research.hint_select";
pub const HINT_CLOSE: &str = "deep_research.hint_close";
pub const HINT_START: &str = "deep_research.hint_start";
pub const HINT_BACK: &str = "deep_research.hint_back";
pub const ROUNDS_TOKENS: &str = "deep_research.rounds_tokens";

pub fn select_depth_hint() -> String {
    rust_i18n::t!("deep_research.select_depth").to_string()
}

pub fn question_hint(depth: &str) -> String {
    rust_i18n::t!("deep_research.question_hint", depth = depth).to_string()
}

pub fn empty_question() -> String {
    rust_i18n::t!("deep_research.empty_question").to_string()
}

pub fn depth_label(depth: lh_core::DeepResearchDepth) -> String {
    let profile = lh_core::DepthProfile::for_depth(depth);
    format!(
        "{} ({}, up to {} rounds, {} tokens)",
        depth.as_str(),
        profile.output_shape,
        profile.max_rounds,
        profile.token_budget
    )
}
pub(super) const NO_WEB_TOOLS: &str = "deep_research.no_web_tools";
