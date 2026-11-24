pub fn title() -> String {
    rust_i18n::t!("research.title").to_string()
}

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
