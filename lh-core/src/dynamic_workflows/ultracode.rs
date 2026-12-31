use std::ops::Range;

use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey};

use super::strings::INVALID_ULTRACODE_KEYWORD;

const WORD: &str = "ultracode";
const SHORTEST_CODE_FENCE: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UltracodeKeywordKey;

impl ConfigurationKey for UltracodeKeywordKey {
    const NAME: &'static str = "dynamic_workflows.ultracode_keyword";
    type Value = bool;
    fn parse(text: &str) -> Option<bool> {
        match text {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }
    }
    fn default_text() -> Option<&'static str> {
        Some("on")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_ULTRACODE_KEYWORD, value = value).to_string()
    }
}

impl UltracodeKeywordKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(true)
    }
}

pub fn ultracode_words(text: &str) -> Vec<Range<usize>> {
    if is_command(text) {
        return Vec::new();
    }
    let found: Vec<Range<usize>> = text
        .to_ascii_lowercase()
        .match_indices(WORD)
        .map(|(start, word)| start..start + word.len())
        .filter(|word| is_whole_word(text, word))
        .collect();
    if found.is_empty() {
        return found;
    }
    let code = code_ranges(text);
    found
        .into_iter()
        .filter(|word| !code.iter().any(|code| code.contains(&word.start)))
        .collect()
}

fn is_command(text: &str) -> bool {
    text.trim_start()
        .strip_prefix('/')
        .and_then(|rest| rest.split(char::is_whitespace).next())
        .is_some_and(|name| !name.contains('/'))
}

fn is_whole_word(text: &str, word: &Range<usize>) -> bool {
    let before = text.get(..word.start).and_then(|text| text.chars().last());
    let mut after = text.get(word.end..).unwrap_or_default().chars();
    let next = after.next();
    let continues_name = matches!(next, Some('.' | ':' | '='))
        && after
            .next()
            .is_some_and(|next| next.is_ascii_alphanumeric());
    let joins = |character: char| {
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '/' | '\\')
    };
    !continues_name
        && !next.is_some_and(joins)
        && !before.is_some_and(|before| joins(before) || matches!(before, '.' | '@' | '#' | '$'))
}

fn code_ranges(text: &str) -> Vec<Range<usize>> {
    let marks = backtick_runs(text);
    let mut ranges = Vec::new();
    let mut index = 0;
    while let Some(opening) = marks.get(index) {
        let closing = marks
            .iter()
            .enumerate()
            .skip(index + 1)
            .find(|(_, mark)| mark.len() == opening.len());
        index = match closing {
            Some((closing_index, closing)) => {
                ranges.push(opening.start..closing.end);
                closing_index + 1
            }
            None if opening.len() >= SHORTEST_CODE_FENCE => {
                ranges.push(opening.start..text.len());
                marks.len()
            }
            None => index + 1,
        };
    }
    ranges
}

fn backtick_runs(text: &str) -> Vec<Range<usize>> {
    text.match_indices('`')
        .fold(Vec::new(), |mut runs, (at, _)| {
            match runs.last_mut() {
                Some(run) if run.end == at => run.end = at + 1,
                _ => runs.push(at..at + 1),
            }
            runs
        })
}
