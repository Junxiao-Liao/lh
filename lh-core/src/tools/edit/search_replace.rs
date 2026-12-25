use rust_i18n::t;

use super::{
    exact::Replacement,
    strings::{
        EDIT_BLOCK_MARKER_IN_REPLACE, EDIT_BLOCK_MARKER_IN_SEARCH, EDIT_BLOCK_NONE_FOUND,
        EDIT_BLOCK_PARSE, EDIT_BLOCK_SEARCH_EMPTY, EDIT_BLOCK_SEARCH_EXPECTED,
        EDIT_BLOCK_WITHOUT_REPLACE_MARKER, EDIT_BLOCK_WITHOUT_SEPARATOR,
    },
};

const SEARCH_MARKER: &str = "<<<<<<< SEARCH";
const SEPARATOR: &str = "=======";
const REPLACE_MARKER: &str = ">>>>>>> REPLACE";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BlockError {
    pub line: usize,
    pub detail: String,
}

impl BlockError {
    pub(super) fn message(&self) -> String {
        t!(
            EDIT_BLOCK_PARSE,
            line = self.line,
            detail = self.detail.as_str()
        )
        .to_string()
    }
}

pub(super) fn parse_blocks(blocks: &str) -> Result<Vec<Replacement>, BlockError> {
    let mut replacements = Vec::new();
    let mut lines = blocks.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        if line != SEARCH_MARKER {
            return Err(error(index + 1, EDIT_BLOCK_SEARCH_EXPECTED));
        }
        let mut old = Vec::new();
        let mut separated = false;
        for (inner_index, inner) in lines.by_ref() {
            if inner == SEPARATOR {
                separated = true;
                break;
            }
            if inner == SEARCH_MARKER || inner == REPLACE_MARKER {
                return Err(error(inner_index + 1, EDIT_BLOCK_MARKER_IN_SEARCH));
            }
            old.push(inner);
        }
        if !separated {
            return Err(error(index + 1, EDIT_BLOCK_WITHOUT_SEPARATOR));
        }
        let mut new = Vec::new();
        let mut closed = false;
        for (inner_index, inner) in lines.by_ref() {
            if inner == REPLACE_MARKER {
                closed = true;
                break;
            }
            if inner == SEARCH_MARKER || inner == SEPARATOR {
                return Err(error(inner_index + 1, EDIT_BLOCK_MARKER_IN_REPLACE));
            }
            new.push(inner);
        }
        if !closed {
            return Err(error(index + 1, EDIT_BLOCK_WITHOUT_REPLACE_MARKER));
        }
        if old.is_empty() {
            return Err(error(index + 1, EDIT_BLOCK_SEARCH_EMPTY));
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
        return Err(error(1, EDIT_BLOCK_NONE_FOUND));
    }
    Ok(replacements)
}

fn error(line: usize, detail: &str) -> BlockError {
    BlockError {
        line,
        detail: t!(detail).to_string(),
    }
}
