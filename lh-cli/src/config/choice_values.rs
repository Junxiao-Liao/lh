use lh_core::api::models::WireProtocol;
use rust_i18n::t;

type ChoiceValue = (&'static str, &'static str);

const APPROVAL_MODES: &[ChoiceValue] = &[
    ("manual", "config.meaning_manual"),
    ("allow_edits", "config.meaning_allow_edits"),
    ("auto", "config.meaning_auto"),
    #[cfg(feature = "bundled")]
    ("more_auto", "config.meaning_more_auto"),
    ("yolo", "config.meaning_yolo"),
];

const EDIT_MODES: &[ChoiceValue] = &[
    ("exact", "config.meaning_exact"),
    ("hashline", "config.meaning_hashline"),
    ("search_replace", "config.meaning_search_replace"),
    ("patch", "config.meaning_patch"),
    ("lazy", "config.meaning_lazy"),
];

const RESEARCH_DEPTHS: &[&str] = &["quick", "standard", "deep", "very_deep"];

pub fn choice_values(key: &str) -> Option<Vec<String>> {
    let names: Vec<&str> = match key {
        "approval.mode" => APPROVAL_MODES.iter().map(|(value, _)| *value).collect(),
        "edit.mode" => EDIT_MODES.iter().map(|(value, _)| *value).collect(),
        "protocol" => WireProtocol::ALL
            .iter()
            .map(|format| format.as_str())
            .collect(),
        "deep_research.default_depth" => RESEARCH_DEPTHS.to_vec(),
        "subagents.general.enabled" | "deep_research.parallel" => vec!["true", "false"],
        _ => return None,
    };
    Some(names.into_iter().map(str::to_owned).collect())
}

pub fn value_meaning(key: &str, value: &str) -> String {
    let meanings = match key {
        "approval.mode" => APPROVAL_MODES,
        "edit.mode" => EDIT_MODES,
        "protocol" => &[("auto", "config.meaning_protocol_auto")],
        "theme" => &[("auto", "config.meaning_theme_auto")],
        _ => return String::new(),
    };
    meanings
        .iter()
        .find(|(candidate, _)| *candidate == value)
        .map_or_default(|(_, meaning)| t!(*meaning).to_string())
}
