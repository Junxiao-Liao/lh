pub fn literal_phase_names(script: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut rest = script;
    let mut before = ' ';
    while let Some(character) = rest.chars().next() {
        let starts_with_dots = rest.starts_with("..");
        let after = if starts_with_dots {
            rest.trim_start_matches('.')
        } else if let Some(comment) = rest.strip_prefix("--") {
            after_long_bracket(comment).unwrap_or_else(|| {
                comment
                    .find('\n')
                    .map_or("", |end| after_byte(comment, end))
            })
        } else if let Some(after) = after_long_bracket(rest) {
            after
        } else if let Some((_, after)) = quoted(rest) {
            after
        } else if is_word_character(character) {
            let end = rest
                .find(|character| !is_word_character(character))
                .unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            if word == "phase"
                && !matches!(before, '.' | ':')
                && let Some(name) = only_literal_argument(after)
                && !names.iter().any(|known| known == name)
            {
                names.push(name.to_owned());
            }
            after
        } else {
            after_byte(rest, 0)
        };
        if !character.is_whitespace() {
            before = if starts_with_dots { ' ' } else { character };
        }
        rest = after;
    }
    names
}

fn is_word_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn after_byte(text: &str, start: usize) -> &str {
    let mut characters = text.get(start..).unwrap_or_default().chars();
    characters.next();
    characters.as_str()
}

fn only_literal_argument(after_name: &str) -> Option<&str> {
    let call = after_name.trim_start();
    match call.strip_prefix('(') {
        Some(arguments) => {
            let (name, after) = quoted(arguments.trim_start())?;
            after.trim_start().starts_with(')').then_some(name)
        }
        None => quoted(call).map(|(name, _)| name),
    }
    .filter(|name| !name.contains('\\'))
}

fn quoted(text: &str) -> Option<(&str, &str)> {
    let quote = text
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''))?;
    let inside = after_byte(text, 0);
    let mut escaped = false;
    let end = inside.find(|character| {
        let ends = character == quote && !escaped;
        escaped = character == '\\' && !escaped;
        ends
    });
    Some(match end {
        Some(end) => (inside.get(..end)?, after_byte(inside, end)),
        None => (inside, ""),
    })
}

fn after_long_bracket(text: &str) -> Option<&str> {
    let inside = text.strip_prefix('[')?;
    let level = inside.find(|character| character != '=')?;
    let content = inside.get(level..)?.strip_prefix('[')?;
    let close = format!("]{}]", "=".repeat(level));
    Some(
        content
            .split_once(close.as_str())
            .map_or("", |(_, after)| after),
    )
}
