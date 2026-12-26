const LONGEST_TITLE_CHARACTERS: usize = 100;

pub(crate) fn title_of_prompt(prompt: &str) -> String {
    let line = prompt
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match line.char_indices().nth(LONGEST_TITLE_CHARACTERS) {
        Some((end, _)) => format!("{}…", whole_words(&line, end)),
        None => line,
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
