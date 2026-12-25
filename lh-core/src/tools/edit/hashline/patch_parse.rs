use rust_i18n::t;

use crate::tools::edit::strings::{
    HASHLINE_ANCHOR_EXPECTED, HASHLINE_BEGIN_EXPECTED, HASHLINE_CUT_WITH_PAYLOAD,
    HASHLINE_DUPLICATE_SECTION, HASHLINE_END_EXPECTED, HASHLINE_LINE_NUMBER_EXPECTED,
    HASHLINE_LINE_NUMBER_TOO_LARGE, HASHLINE_MINUS_ROWS, HASHLINE_OPERATION_EXPECTED,
    HASHLINE_OPERATION_OR_HEADER_EXPECTED, HASHLINE_OPERATION_OUTSIDE_SECTION,
    HASHLINE_PUT_WITHOUT_COLON, HASHLINE_RANGE_INVERTED, HASHLINE_RANGE_TOO_LONG,
    HASHLINE_SECTION_HEADER_EXPECTED, HASHLINE_SECTION_PATH_EMPTY,
    HASHLINE_SECTION_WITHOUT_OPERATIONS, HASHLINE_WITHOUT_SECTIONS,
};

const MAX_RANGE: u64 = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Patch {
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    pub path: String,
    pub tag: Option<String>,
    pub ops: Vec<Op>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Replace {
        start: u64,
        end: u64,
        body: Vec<String>,
    },
    InsertBefore {
        line: u64,
        body: Vec<String>,
    },
    InsertAfter {
        line: Option<u64>,
        body: Vec<String>,
    },
    Delete {
        start: u64,
        end: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParseError {
    pub line: usize,
    pub detail: String,
}

pub(crate) fn parse(input: &str) -> Result<Patch, ParseError> {
    let lines: Vec<&str> = input.lines().collect();
    let mut index = 0;
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Option<Section> = None;
    let mut pending: Option<PendingOp> = None;
    if lines.first().map(|line| line.trim()) != Some("*** Begin Patch") {
        return Err(error(1, HASHLINE_BEGIN_EXPECTED));
    }
    index += 1;
    while let Some(&line) = lines.get(index) {
        let trimmed = line.trim();
        if trimmed == "*** End Patch" {
            flush(&mut pending, &mut current, index)?;
            sections.extend(current.take());
            return finish(sections, index);
        }
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            flush(&mut pending, &mut current, index)?;
            sections.extend(current.take());
            current = Some(parse_header(header, index)?);
            index += 1;
            continue;
        }
        if current.is_none() {
            if trimmed.is_empty() || trimmed.starts_with('#') {
                index += 1;
                continue;
            }
            return Err(error(index + 1, HASHLINE_SECTION_HEADER_EXPECTED));
        }
        if trimmed.starts_with("PUT ") || trimmed.starts_with("CUT ") {
            flush(&mut pending, &mut current, index)?;
            pending = Some(parse_op(trimmed, index)?);
            index += 1;
            continue;
        }
        if let Some(op) = pending.as_mut() {
            if line.starts_with('-') {
                return Err(error(index + 1, HASHLINE_MINUS_ROWS));
            }
            let payload = line.strip_prefix('+').unwrap_or(line);
            op.body.push(payload.to_owned());
            index += 1;
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            index += 1;
            continue;
        }
        return Err(error(index + 1, HASHLINE_OPERATION_OR_HEADER_EXPECTED));
    }
    Err(error(lines.len(), HASHLINE_END_EXPECTED))
}

struct PendingOp {
    kind: PendingKind,
    body: Vec<String>,
}

enum PendingKind {
    Replace { start: u64, end: u64 },
    InsertBefore { line: u64 },
    InsertAfter { line: Option<u64> },
    Delete { start: u64, end: u64 },
}

fn flush(
    pending: &mut Option<PendingOp>,
    current: &mut Option<Section>,
    index: usize,
) -> Result<(), ParseError> {
    let Some(op) = pending.take() else {
        return Ok(());
    };
    let section = current
        .as_mut()
        .ok_or_else(|| error(index + 1, HASHLINE_OPERATION_OUTSIDE_SECTION))?;
    let op = match op.kind {
        PendingKind::Replace { start, end } => {
            if op.body.is_empty() {
                Op::Delete { start, end }
            } else {
                Op::Replace {
                    start,
                    end,
                    body: op.body,
                }
            }
        }
        PendingKind::InsertBefore { line } => Op::InsertBefore {
            line,
            body: op.body,
        },
        PendingKind::InsertAfter { line } => Op::InsertAfter {
            line,
            body: op.body,
        },
        PendingKind::Delete { start, end } => {
            if !op.body.is_empty() {
                return Err(error(index + 1, HASHLINE_CUT_WITH_PAYLOAD));
            }
            Op::Delete { start, end }
        }
    };
    section.ops.push(op);
    Ok(())
}

fn finish(sections: Vec<Section>, index: usize) -> Result<Patch, ParseError> {
    if sections.is_empty() {
        return Err(error(index + 1, HASHLINE_WITHOUT_SECTIONS));
    }
    let mut paths: Vec<&str> = Vec::new();
    for section in &sections {
        if section.ops.is_empty() {
            return Err(error(index + 1, HASHLINE_SECTION_WITHOUT_OPERATIONS));
        }
        if paths.contains(&section.path.as_str()) {
            return Err(error(index + 1, HASHLINE_DUPLICATE_SECTION));
        }
        paths.push(&section.path);
    }
    Ok(Patch { sections })
}

fn parse_header(header: &str, index: usize) -> Result<Section, ParseError> {
    if header.is_empty() {
        return Err(error(index + 1, HASHLINE_SECTION_PATH_EMPTY));
    }
    let (path, tag) = match header.rsplit_once('#') {
        Some((path, suffix))
            if suffix.len() == 4 && suffix.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            (path, Some(suffix.to_ascii_uppercase()))
        }
        _ => (header, None),
    };
    if path.is_empty() {
        return Err(error(index + 1, HASHLINE_SECTION_PATH_EMPTY));
    }
    Ok(Section {
        path: path.to_owned(),
        tag,
        ops: Vec::new(),
    })
}

fn parse_op(text: &str, index: usize) -> Result<PendingOp, ParseError> {
    let (verb, rest) = text
        .split_once(' ')
        .ok_or_else(|| error(index + 1, HASHLINE_ANCHOR_EXPECTED))?;
    let rest = rest.trim();
    match verb {
        "CUT" => {
            let (start, end) = parse_range(rest, index)?;
            Ok(PendingOp {
                kind: PendingKind::Delete { start, end },
                body: Vec::new(),
            })
        }
        "PUT" => {
            let anchor = rest
                .strip_suffix(':')
                .ok_or_else(|| error(index + 1, HASHLINE_PUT_WITHOUT_COLON))?;
            let anchor = anchor.trim();
            let kind = if let Some(number) = anchor.strip_prefix('<') {
                PendingKind::InsertBefore {
                    line: parse_number(number.trim(), index)?,
                }
            } else if let Some(number) = anchor.strip_prefix('>') {
                let number = number.trim();
                PendingKind::InsertAfter {
                    line: if number == "$" {
                        None
                    } else {
                        Some(parse_number(number, index)?)
                    },
                }
            } else {
                let (start, end) = parse_range(anchor, index)?;
                PendingKind::Replace { start, end }
            };
            Ok(PendingOp {
                kind,
                body: Vec::new(),
            })
        }
        _ => Err(error(index + 1, HASHLINE_OPERATION_EXPECTED)),
    }
}

fn parse_range(text: &str, index: usize) -> Result<(u64, u64), ParseError> {
    let (start, end) = match text.split_once(".=") {
        Some((start, end)) => (start.trim(), end.trim()),
        None => match text.split_once('-') {
            Some((start, end)) => (start.trim(), end.trim()),
            None => (text, text),
        },
    };
    let start = parse_number(start, index)?;
    let end = parse_number(end, index)?;
    if end < start {
        return Err(error(index + 1, HASHLINE_RANGE_INVERTED));
    }
    if end > MAX_RANGE {
        return Err(error(index + 1, HASHLINE_RANGE_TOO_LONG));
    }
    Ok((start, end))
}

fn parse_number(text: &str, index: usize) -> Result<u64, ParseError> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) || text.starts_with('0') {
        return Err(error(index + 1, HASHLINE_LINE_NUMBER_EXPECTED));
    }
    text.parse::<u64>()
        .map_err(|_| error(index + 1, HASHLINE_LINE_NUMBER_TOO_LARGE))
}

fn error(line: usize, detail: &str) -> ParseError {
    ParseError {
        line,
        detail: t!(detail).to_string(),
    }
}
