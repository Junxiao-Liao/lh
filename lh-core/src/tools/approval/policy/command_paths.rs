use std::path::{Path, PathBuf};

use crate::tools::approval::path_resolution;

const HOME_VARIABLES: [&str; 2] = ["$HOME", "${HOME}"];
const WORDS_THAT_NAME_NO_FILE: [&str; 7] = [
    "//",
    "/dev/null",
    "/dev/stdin",
    "/dev/stdout",
    "/dev/stderr",
    "/dev/tty",
    "/dev/zero",
];

pub(super) fn every_named_path(
    command: &str,
    working_directory: &Path,
    is_allowed: impl Fn(&Path) -> bool,
) -> bool {
    without_embedded_documents(command)
        .split([';', '|', '&', '\n', '(', ')', '`'])
        .flat_map(|part| words(part).skip(1))
        .filter_map(|word| named_path(word, working_directory))
        .all(|path| is_allowed(&path))
}

fn without_embedded_documents(command: &str) -> String {
    let mut open_document: Option<&str> = None;
    command
        .lines()
        .filter(|line| match open_document {
            Some(end) => {
                if line.trim() == end {
                    open_document = None;
                }
                false
            }
            None => {
                open_document = end_of_opened_document(line);
                true
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn end_of_opened_document(line: &str) -> Option<&str> {
    let (_, after) = line.split_once("<<")?;
    after
        .trim_start_matches('-')
        .trim_start()
        .trim_start_matches(['\'', '"', '\\'])
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .next()
        .filter(|end| !end.is_empty())
}

fn words(part: &str) -> impl Iterator<Item = &str> {
    part.trim_start()
        .split(|character: char| character.is_whitespace() || matches!(character, '<' | '>' | '='))
        .map(|word| word.trim_matches(['"', '\'', ',']))
}

fn named_path(word: &str, working_directory: &Path) -> Option<PathBuf> {
    if WORDS_THAT_NAME_NO_FILE.contains(&word) {
        return None;
    }
    let from_home = HOME_VARIABLES
        .iter()
        .find_map(|variable| word.strip_prefix(variable))
        .map(|rest| format!("~{rest}"));
    let before_wildcards = from_home
        .as_deref()
        .unwrap_or(word)
        .split(['*', '?', '[', '{'])
        .next()?;
    path_resolution::resolve(working_directory, before_wildcards)
        .ok()
        .filter(|path| starts_in_an_existing_directory(path))
}

fn starts_in_an_existing_directory(path: &Path) -> bool {
    path.ancestors()
        .filter(|ancestor| ancestor.parent().is_some())
        .last()
        .is_none_or(Path::exists)
}
