use std::collections::BTreeSet;

use lh_core::api::config::Configuration;
use rust_i18n::t;

pub(crate) fn ignored_settings_notice(configuration: &Configuration) -> Option<String> {
    let settings = configuration
        .ignored()
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    (!settings.is_empty())
        .then(|| t!("app.ignored_settings", settings = settings.as_str()).to_string())
}
