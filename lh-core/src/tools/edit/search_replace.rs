use rust_i18n::t;

use super::{exact::Replacement, strings::EDIT_BLOCK_PARSE};

const SEARCH_MARKER: &str = "<<<<<<< SEARCH";
const SEPARATOR: &str = "=======";
const REPLACE_MARKER: &str = ">>>>>>> REPLACE";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockError {
    pub line: usize,
    pub detail: String,
}

impl BlockError {
    pub fn message(&self) -> String {
        t!(
            EDIT_BLOCK_PARSE,
            line = self.line,
            detail = self.detail.as_str()
        )
        .to_string()
    }
}

/// Parses aider-style delimiter blocks into exact replacements. The markers
/// are whole lines; content between them is verbatim.
pub fn parse_blocks(blocks: &str) -> Result<Vec<Replacement>, BlockError> {
    let mut replacements = Vec::new();
    let mut lines = blocks.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        if line != SEARCH_MARKER {
            return Err(error(index + 1, "expected <<<<<<< SEARCH"));
        }
        let mut old = Vec::new();
        let mut separated = false;
        for (inner_index, inner) in lines.by_ref() {
            if inner == SEPARATOR {
                separated = true;
                break;
            }
            if inner == SEARCH_MARKER || inner == REPLACE_MARKER {
                return Err(error(
                    inner_index + 1,
                    "unexpected marker inside SEARCH content",
                ));
            }
            old.push(inner);
        }
        if !separated {
            return Err(error(index + 1, "SEARCH block has no ======= separator"));
        }
        let mut new = Vec::new();
        let mut closed = false;
        for (inner_index, inner) in lines.by_ref() {
            if inner == REPLACE_MARKER {
                closed = true;
                break;
            }
            if inner == SEARCH_MARKER || inner == SEPARATOR {
                return Err(error(
                    inner_index + 1,
                    "unexpected marker inside REPLACE content",
                ));
            }
            new.push(inner);
        }
        if !closed {
            return Err(error(
                index + 1,
                "REPLACE block has no >>>>>>> REPLACE marker",
            ));
        }
        if old.is_empty() {
            return Err(error(index + 1, "SEARCH content must not be empty"));
        }
        replacements.push(Replacement {
            old_text: format!("{}\n", old.join("\n")),
            new_text: if new.is_empty() {
                String::new()
            } else {
                format!("{}\n", new.join("\n"))
            },
        });
    }
    if replacements.is_empty() {
        return Err(error(1, "no SEARCH/REPLACE blocks found"));
    }
    Ok(replacements)
}

fn error(line: usize, detail: &str) -> BlockError {
    BlockError {
        line,
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn blocks_become_line_complete_replacements() {
        let blocks = "<<<<<<< SEARCH\nbeta\n=======\nBETA\n>>>>>>> REPLACE\n\
                      <<<<<<< SEARCH\ngamma\n=======\n>>>>>>> REPLACE\n";
        let replacements = parse_blocks(blocks).unwrap();
        assert_eq!(
            replacements,
            vec![
                Replacement {
                    old_text: "beta\n".into(),
                    new_text: "BETA\n".into()
                },
                Replacement {
                    old_text: "gamma\n".into(),
                    new_text: String::new()
                }
            ]
        );
    }

    #[test]
    fn malformed_blocks_fail_by_line() {
        assert!(parse_blocks("not a block").is_err());
        assert!(parse_blocks("<<<<<<< SEARCH\nx\n>>>>>>> REPLACE\n").is_err());
        assert!(parse_blocks("<<<<<<< SEARCH\n=======\n>>>>>>> REPLACE\n").is_err());
        assert!(parse_blocks("<<<<<<< SEARCH\nx\n=======\ny\n").is_err());
        assert!(parse_blocks("").is_err());
    }
}
