use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};

pub struct FuzzyMatcher {
    matcher: Matcher,
    pattern: Pattern,
    buffer: Vec<char>,
}

impl FuzzyMatcher {
    pub fn new(query: &str) -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            pattern: Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart),
            buffer: Vec::new(),
        }
    }

    pub fn score(&mut self, candidate: &str) -> Option<i32> {
        self.buffer.clear();
        let haystack = Utf32Str::new(candidate, &mut self.buffer);
        self.pattern
            .score(haystack, &mut self.matcher)
            .map(|score| score as i32)
    }
}

pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    if query.trim().is_empty() {
        return Some(0);
    }
    FuzzyMatcher::new(query).score(candidate)
}

pub fn filter_ranked(items: &[String], query: &str) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..items.len()).collect();
    }
    let mut matcher = FuzzyMatcher::new(query);
    let mut scored: Vec<(usize, i32)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| matcher.score(item).map(|score| (index, score)))
        .collect();
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    scored.into_iter().map(|(index, _)| index).collect()
}
