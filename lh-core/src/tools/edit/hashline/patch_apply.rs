use super::patch_parse::{Op, Section};
use crate::tools::files::lines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    AnchorOutOfRange { line: u64 },
    Overlap { line: u64 },
    NoChange,
}

/// Applies one section's operations to the snapshot text. Anchors are line
/// numbers in that text; spans must be disjoint and inserts may not land
/// inside a replaced or deleted span.
pub fn apply(text: &str, section: &Section) -> Result<String, ApplyError> {
    let lines = lines(text);
    let total = lines.len() as u64;
    let mut spans: Vec<(u64, u64)> = Vec::new();
    for op in &section.ops {
        match op {
            Op::Replace { start, end, .. } | Op::Delete { start, end } => {
                if *start < 1 || *end > total || end < start {
                    return Err(ApplyError::AnchorOutOfRange { line: *start });
                }
                spans.push((*start, *end));
            }
            Op::InsertBefore { line, .. } => {
                if *line < 1 || *line > total + 1 {
                    return Err(ApplyError::AnchorOutOfRange { line: *line });
                }
            }
            Op::InsertAfter {
                line: Some(line), ..
            } => {
                if *line < 1 || *line > total {
                    return Err(ApplyError::AnchorOutOfRange { line: *line });
                }
            }
            Op::InsertAfter { line: None, .. } => {}
        }
    }
    for (index, (start, end)) in spans.iter().enumerate() {
        for (other_start, other_end) in &spans[index + 1..] {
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
        out.push(lines[(position - 1) as usize].to_owned());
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::edit::hashline::patch_parse::parse;

    fn section(input: &str) -> Section {
        let mut patch = parse(input).unwrap();
        patch.sections.remove(0)
    }

    #[test]
    fn replaces_inserts_and_deletes_apply_against_the_snapshot() {
        let text = "a\nb\nc\nd\ne\n";
        let section = section(
            "*** Begin Patch\n[f#0000]\nPUT 2.=3:\n+B\n+C\nPUT >4:\n+d2\nCUT 5\n*** End Patch\n",
        );
        assert_eq!(apply(text, &section).unwrap(), "a\nB\nC\nd\nd2\n");
    }

    #[test]
    fn bof_and_eof_inserts_extend_the_file() {
        let section =
            section("*** Begin Patch\n[f#0000]\nPUT <1:\n+first\nPUT >$:\n+last\n*** End Patch\n");
        assert_eq!(
            apply("middle\n", &section).unwrap(),
            "first\nmiddle\nlast\n"
        );
    }

    #[test]
    fn an_empty_file_gains_a_trailing_newline() {
        let section = section("*** Begin Patch\n[f#0000]\nPUT >$:\n+new\n*** End Patch\n");
        assert_eq!(apply("", &section).unwrap(), "new\n");
    }

    #[test]
    fn overlapping_spans_and_out_of_range_anchors_are_refused() {
        let overlap =
            section("*** Begin Patch\n[f#0000]\nPUT 2.=4:\n+x\nCUT 3.=5\n*** End Patch\n");
        assert_eq!(
            apply("a\nb\nc\nd\ne\n", &overlap),
            Err(ApplyError::Overlap { line: 3 })
        );
        let beyond = section("*** Begin Patch\n[f#0000]\nCUT 9\n*** End Patch\n");
        assert_eq!(
            apply("a\n", &beyond),
            Err(ApplyError::AnchorOutOfRange { line: 9 })
        );
        let inside =
            section("*** Begin Patch\n[f#0000]\nPUT 2.=4:\n+x\nPUT >3:\n+y\n*** End Patch\n");
        assert!(matches!(
            apply("a\nb\nc\nd\ne\n", &inside),
            Err(ApplyError::Overlap { .. })
        ));
    }

    #[test]
    fn an_identical_result_is_a_no_change_rejection() {
        let section = section("*** Begin Patch\n[f#0000]\nPUT 1:\n+a\n*** End Patch\n");
        assert_eq!(apply("a\n", &section), Err(ApplyError::NoChange));
    }
}
