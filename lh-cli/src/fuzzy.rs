pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let haystack_lower = candidate.to_ascii_lowercase();
    let haystack_chars: Vec<char> = haystack_lower.chars().collect();
    let mut total_score = 0i32;
    for token in &tokens {
        let score = score_token(token, &haystack_lower, &haystack_chars)?;
        total_score += score;
    }
    total_score -= (candidate.len().min(200) as i32) / 8;
    Some(total_score)
}

pub fn filter_ranked(items: &[String], query: &str) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..items.len()).collect();
    }
    let mut scored: Vec<(usize, i32)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| fuzzy_score(query, item).map(|score| (index, score)))
        .collect();
    scored.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    scored.into_iter().map(|(index, _)| index).collect()
}

fn score_token(token: &str, haystack: &str, haystack_chars: &[char]) -> Option<i32> {
    if let Some(pos) = haystack.find(token) {
        let boundary_bonus = if pos == 0 {
            60
        } else {
            let prev = haystack[..pos].chars().next_back().unwrap_or(' ');
            if is_boundary(prev) { 40 } else { 15 }
        };
        let exact_bonus = if haystack == token { 100 } else { 0 };
        return Some(120 + boundary_bonus + exact_bonus - (pos.min(80) as i32));
    }

    let needle: Vec<char> = token.chars().collect();
    if needle.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut cursor = 0usize;
    let mut consecutive = 0i32;
    let mut first_match: Option<usize> = None;
    for &wanted in &needle {
        let mut found = None;
        for (index, &ch) in haystack_chars.iter().enumerate().skip(cursor) {
            if ch == wanted {
                found = Some(index);
                break;
            }
        }
        let pos = found?;
        if first_match.is_none() {
            first_match = Some(pos);
        }
        if pos == cursor && cursor > 0 {
            consecutive += 1;
            score += 12 + consecutive * 4;
        } else {
            consecutive = 0;
            score += 4;
            if pos == 0 || is_boundary(haystack_chars[pos - 1]) {
                score += 18;
            }
        }
        cursor = pos + 1;
    }
    let span = cursor.saturating_sub(first_match.unwrap_or(0));
    score -= (span.saturating_sub(needle.len()).min(100) as i32) * 2;
    Some(score)
}

fn is_boundary(ch: char) -> bool {
    matches!(ch, '/' | '-' | '_' | '.' | ':' | ' ' | '@' | '(')
}
