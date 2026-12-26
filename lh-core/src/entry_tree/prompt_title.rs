const LONGEST_TITLE_CHARACTERS: usize = 100;

pub(crate) fn title_of_prompt(prompt: &str) -> String {
    let prompt = prompt.trim();
    let first_line = prompt.lines().next().unwrap_or_default().trim_end();
    let title = match first_line.char_indices().nth(LONGEST_TITLE_CHARACTERS) {
        Some((end, _)) => whole_words(first_line, end),
        None => first_line,
    };
    if title.len() < prompt.len() {
        format!("{title}…")
    } else {
        title.to_owned()
    }
}

fn whole_words(line: &str, end: usize) -> &str {
    let cut = &line[..end];
    if line[end..].starts_with(char::is_whitespace) {
        return cut.trim_end();
    }
    match cut.rfind(char::is_whitespace) {
        Some(space) => cut[..space].trim_end(),
        None => cut,
    }
}
