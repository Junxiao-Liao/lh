use std::ops::RangeInclusive;

use rust_i18n::t;

use super::{
    goal::GoalLimits,
    strings::{INVALID_MAX_TURNS, INVALID_MAX_TURNS_WITHOUT_PROGRESS},
};
use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

const TURNS: RangeInclusive<i64> = 1..=500;
const TURNS_WITHOUT_PROGRESS: RangeInclusive<i64> = 1..=20;
const USUAL_TURNS: i64 = 64;
const USUAL_TURNS_WITHOUT_PROGRESS: i64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GoalMaxTurnsKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GoalMaxTurnsWithoutProgressKey;

fn number_within(text: &str, range: &RangeInclusive<i64>) -> Option<i64> {
    text.trim()
        .parse()
        .ok()
        .filter(|number| range.contains(number))
}

impl ConfigurationKey for GoalMaxTurnsKey {
    const NAME: &'static str = "goal.max_turns";
    type Value = i64;
    fn parse(text: &str) -> Option<i64> {
        number_within(text, &TURNS)
    }
    fn default_text() -> Option<&'static str> {
        Some("64")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MAX_TURNS, value = value).to_string()
    }
}

impl ConfigurationKey for GoalMaxTurnsWithoutProgressKey {
    const NAME: &'static str = "goal.max_turns_without_progress";
    type Value = i64;
    fn parse(text: &str) -> Option<i64> {
        number_within(text, &TURNS_WITHOUT_PROGRESS)
    }
    fn default_text() -> Option<&'static str> {
        Some("3")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MAX_TURNS_WITHOUT_PROGRESS, value = value).to_string()
    }
}

pub(crate) fn goal_limits(configuration: &Configuration) -> GoalLimits {
    GoalLimits {
        turns: configuration
            .resolved_text(GoalMaxTurnsKey::NAME)
            .and_then(GoalMaxTurnsKey::parse)
            .unwrap_or(USUAL_TURNS),
        turns_without_progress: configuration
            .resolved_text(GoalMaxTurnsWithoutProgressKey::NAME)
            .and_then(GoalMaxTurnsWithoutProgressKey::parse)
            .unwrap_or(USUAL_TURNS_WITHOUT_PROGRESS),
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<GoalMaxTurnsKey>(),
        KeyEntry::of::<GoalMaxTurnsWithoutProgressKey>(),
    ]
}
