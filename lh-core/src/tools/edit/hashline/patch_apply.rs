use super::patch_parse::{Op, Section};
use crate::tools::files::lines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApplyError {
    AnchorOutOfRange { start: u64, end: u64, total: u64 },
    Overlap { line: u64 },
    NoChange,
}

pub(crate) fn apply(text: &str, section: &Section) -> Result<String, ApplyError> {
    let lines = lines(text);
    let total = lines.len() as u64;
    let out_of_range = |start, end| ApplyError::AnchorOutOfRange { start, end, total };
    let mut spans: Vec<(u64, u64)> = Vec::new();
    for op in &section.ops {
        match op {
            Op::Replace { start, end, .. } | Op::Delete { start, end } => {
                if *start < 1 || *end > total || end < start {
                    return Err(out_of_range(*start, *end));
                }
                spans.push((*start, *end));
            }
            Op::InsertBefore { line, .. } => {
                if *line < 1 || *line > total + 1 {
                    return Err(out_of_range(*line, *line));
                }
            }
            Op::InsertAfter {
                line: Some(line), ..
            } => {
                if *line < 1 || *line > total {
                    return Err(out_of_range(*line, *line));
                }
            }
            Op::InsertAfter { line: None, .. } => {}
        }
    }
    for (index, (start, end)) in spans.iter().enumerate() {
        for (other_start, other_end) in spans.get(index + 1..).unwrap_or_default() {
            if start <= other_end && other_start <= end {
                return Err(ApplyError::Overlap {
                    line: (*start).max(*other_start),
                });
            }
        }
    }
    for op in &section.ops {
        match op {
            Op::InsertBefore { line, .. }
                if spans
                    .iter()
                    .any(|(start, end)| *start < *line && *line <= *end) =>
            {
                return Err(ApplyError::Overlap { line: *line });
            }
            Op::InsertAfter {
                line: Some(line), ..
            } if spans
                .iter()
                .any(|(start, end)| *start <= *line && *line < *end) =>
            {
                return Err(ApplyError::Overlap { line: *line });
            }
            _ => {}
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut position: u64 = 1;
    while position <= total {
        emit_inserts(&section.ops, InsertPoint::Before(position), &mut out);
        if let Some((end, body)) = replace_at(&section.ops, position) {
            out.extend(body.iter().cloned());
            emit_inserts(&section.ops, InsertPoint::After(end), &mut out);
            position = end + 1;
            continue;
        }
        if let Some(end) = delete_at(&section.ops, position) {
            emit_inserts(&section.ops, InsertPoint::After(end), &mut out);
            position = end + 1;
            continue;
        }
        if let Some(&line) = lines.get((position - 1) as usize) {
            out.push(line.to_owned());
        }
        emit_inserts(&section.ops, InsertPoint::After(position), &mut out);
        position += 1;
    }
    emit_inserts(&section.ops, InsertPoint::Before(total + 1), &mut out);
    emit_inserts(&section.ops, InsertPoint::Eof, &mut out);
    let mut result = out.join("\n");
    if !result.is_empty() && (text.ends_with('\n') || text.is_empty()) {
        result.push('\n');
    }
    if result == text {
        return Err(ApplyError::NoChange);
    }
    Ok(result)
}

#[derive(Clone, Copy)]
enum InsertPoint {
    Before(u64),
    After(u64),
    Eof,
}

fn emit_inserts(ops: &[Op], point: InsertPoint, out: &mut Vec<String>) {
    for op in ops {
        match (op, &point) {
            (Op::InsertBefore { line, body }, InsertPoint::Before(position))
                if line == position =>
            {
                out.extend(body.iter().cloned());
            }
            (
                Op::InsertAfter {
                    line: Some(line),
                    body,
                },
                InsertPoint::After(position),
            ) if line == position => {
                out.extend(body.iter().cloned());
            }
            (Op::InsertAfter { line: None, body }, InsertPoint::Eof) => {
                out.extend(body.iter().cloned());
            }
            _ => {}
        }
    }
}

fn replace_at(ops: &[Op], position: u64) -> Option<(u64, &[String])> {
    ops.iter().find_map(|op| match op {
        Op::Replace { start, end, body } if *start == position => Some((*end, body.as_slice())),
        _ => None,
    })
}

fn delete_at(ops: &[Op], position: u64) -> Option<u64> {
    ops.iter().find_map(|op| match op {
        Op::Delete { start, end } if *start == position => Some(*end),
        _ => None,
    })
}
