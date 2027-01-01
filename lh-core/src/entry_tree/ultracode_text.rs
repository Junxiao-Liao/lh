use std::ops::Range;

const WORD: &str = "ultracode";
const SHORTEST_CODE_FENCE: usize = 3;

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

pub(super) fn strip_ultracode_words(text: &str) -> String {
    let ranges = ultracode_words(text);
    if ranges.is_empty() {
        return text.to_owned();
    }
    let mut offset = 0;
    let mut remaining = ranges.as_slice();
    let mut kept_lines: Vec<String> = Vec::new();
    let mut collapse_following_blank = false;

    for raw_line in text.split('\n') {
        let line_end = offset + raw_line.len();
        let (content, line_ending) = match raw_line.strip_suffix('\r') {
            Some(content) => (content, "\r"),
            None => (raw_line, ""),
        };
        let line_count = remaining
            .iter()
            .take_while(|range| range.start < line_end)
            .count();
        let (line_ranges, rest) = remaining.split_at(line_count);
        remaining = rest;
        if line_ranges.is_empty() {
            if content.trim().is_empty() && collapse_following_blank {
                offset = line_end + 1;
                continue;
            }
            collapse_following_blank = false;
            kept_lines.push(raw_line.to_owned());
        } else {
            let local_ranges: Vec<Range<usize>> = line_ranges
                .iter()
                .map(|range| (range.start - offset)..(range.end - offset))
                .collect();
            match strip_line(content, &local_ranges) {
                Some(cleaned) => {
                    collapse_following_blank = false;
                    kept_lines.push(format!("{cleaned}{line_ending}"));
                }
                None => {
                    collapse_following_blank = kept_lines.is_empty()
                        || kept_lines.last().is_some_and(|line| line.trim().is_empty());
                }
            }
        }
        offset = line_end + 1;
    }

    if collapse_following_blank {
        while kept_lines.last().is_some_and(|line| line.trim().is_empty()) {
            kept_lines.pop();
        }
    }

    kept_lines.join("\n")
}

fn strip_line(line: &str, ranges: &[Range<usize>]) -> Option<String> {
    let mut parts = Vec::with_capacity(ranges.len() + 1);
    let mut cursor = 0;
    for range in ranges {
        if let Some(part) = line.get(cursor..range.start) {
            parts.push(part);
        }
        cursor = range.end;
    }
    if let Some(tail) = line.get(cursor..) {
        parts.push(tail);
    }

    let result = parts.into_iter().fold(String::new(), |mut acc, raw_part| {
        let trimmed_so_far = acc.trim_end_matches(is_horizontal_space);
        if trimmed_so_far.is_empty() {
            acc.clear();
            acc.push_str(trim_leading_trigger_separator(raw_part));
            return acc;
        }
        let right = raw_part.trim_start_matches(is_horizontal_space);
        if right.is_empty() {
            let trimmed_len = trim_trailing_trigger_separators(trimmed_so_far).len();
            acc.truncate(trimmed_len);
            return acc;
        }
        let right = strip_leading_colon(right);
        if right.is_empty() {
            let trimmed_len = trim_trailing_trigger_separators(trimmed_so_far).len();
            acc.truncate(trimmed_len);
            return acc;
        }
        if let Some(first) = right.chars().next()
            && matches!(first, ',' | ';' | ':' | '.' | '!' | '?' | ')' | ']')
        {
            let left_trimmed = if matches!(first, ',' | ';') {
                trimmed_so_far.trim_end_matches(|character| {
                    is_horizontal_space(character) || matches!(character, ',' | ';')
                })
            } else {
                trimmed_so_far
            };
            acc.truncate(left_trimmed.len());
            acc.push_str(right);
        } else {
            acc.truncate(trimmed_so_far.len());
            acc.push(' ');
            acc.push_str(right);
        }
        acc
    });
    let final_text = result.trim_end_matches(is_horizontal_space);
    (!final_text.is_empty()).then(|| final_text.to_owned())
}

fn is_horizontal_space(character: char) -> bool {
    character.is_whitespace() && !matches!(character, '\n' | '\r')
}

fn trim_leading_trigger_separator(text: &str) -> &str {
    let trimmed = text.trim_start_matches(is_horizontal_space);
    let after_punctuation = trimmed.strip_prefix([':', ',', ';']).or_else(|| {
        trimmed
            .strip_prefix(['-', '–', '—'])
            .filter(|rest| rest.is_empty() || rest.starts_with(is_horizontal_space))
    });
    after_punctuation.map_or(trimmed, |rest| rest.trim_start_matches(is_horizontal_space))
}

fn trim_trailing_trigger_separators(text: &str) -> &str {
    let trimmed = text.trim_end_matches(is_horizontal_space);
    let before_punctuation = trimmed.strip_suffix([':', ',', ';']).or_else(|| {
        trimmed
            .strip_suffix(['-', '–', '—'])
            .filter(|rest| rest.is_empty() || rest.ends_with(is_horizontal_space))
    });
    before_punctuation.map_or(trimmed, |rest| rest.trim_end_matches(is_horizontal_space))
}

fn strip_leading_colon(text: &str) -> &str {
    text.strip_prefix(':').map_or(text, |after| {
        let after_space = after.trim_start_matches(is_horizontal_space);
        if after.len() != after_space.len() || after_space.is_empty() {
            after_space
        } else {
            text
        }
    })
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
