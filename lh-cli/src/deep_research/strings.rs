pub(super) const DEEP_RESEARCH_TITLE: &str = "deep_research.title";
pub(super) const STEP_DEPTH: &str = "deep_research.step_depth";
pub(super) const STEP_QUESTION: &str = "deep_research.step_question";
pub(super) const DEPTHS_TITLE: &str = "deep_research.depths_title";
pub(super) const QUESTION_TITLE: &str = "deep_research.question_title";
pub(super) const QUESTION_PLACEHOLDER: &str = "deep_research.question_placeholder";
pub(super) const WARNING_TITLE: &str = "deep_research.warning_title";
pub(super) const HINT_CHOOSE: &str = "deep_research.hint_choose";
pub(super) const HINT_SELECT: &str = "deep_research.hint_select";
pub(super) const HINT_CLOSE: &str = "deep_research.hint_close";
pub(super) const HINT_START: &str = "deep_research.hint_start";
pub(super) const HINT_BACK: &str = "deep_research.hint_back";
pub(super) const ROUNDS_TOKENS: &str = "deep_research.rounds_tokens";

pub(super) fn select_depth_hint() -> String {
    rust_i18n::t!("deep_research.select_depth").to_string()
}

pub(super) fn question_hint(depth: &str) -> String {
    rust_i18n::t!("deep_research.question_hint", depth = depth).to_string()
}

pub(super) fn empty_question() -> String {
    rust_i18n::t!("deep_research.empty_question").to_string()
}

pub(super) fn depth_label(depth: lh_core::api::deep_research::DeepResearchDepth) -> String {
    let profile = lh_core::api::deep_research::DepthProfile::for_depth(depth);
    rust_i18n::t!(
        "deep_research.depth_label",
        depth = depth.as_str(),
        shape = profile.output_shape,
        rounds = profile.max_rounds.to_string(),
        tokens = profile.token_budget.to_string()
    )
    .to_string()
}
pub(super) const NO_WEB_TOOLS: &str = "deep_research.no_web_tools";
