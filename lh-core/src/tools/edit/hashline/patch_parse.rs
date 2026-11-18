const MAX_RANGE: u64 = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub path: String,
    pub tag: Option<String>,
    pub ops: Vec<Op>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Replace {
        start: u64,
        end: u64,
        body: Vec<String>,
    },
    InsertBefore {
        line: u64,
        body: Vec<String>,
    },
    /// `None` anchors at end of file (`PUT >$:`).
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
pub struct ParseError {
    pub line: usize,
    pub detail: String,
}

pub fn parse(input: &str) -> Result<Patch, ParseError> {
    let lines: Vec<&str> = input.lines().collect();
    let mut index = 0;
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Option<Section> = None;
    let mut pending: Option<PendingOp> = None;
    if lines.first().map(|line| line.trim()) != Some("*** Begin Patch") {
        return Err(error(1, "expected *** Begin Patch"));
    }
    index += 1;
    while index < lines.len() {
        let line = lines[index];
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
            return Err(error(index + 1, "expected a [path#TAG] section header"));
        }
        if trimmed.starts_with("PUT ") || trimmed.starts_with("CUT ") {
            flush(&mut pending, &mut current, index)?;
            pending = Some(parse_op(trimmed, index)?);
            index += 1;
            continue;
        }
        if let Some(op) = pending.as_mut() {
            if line.starts_with('-') {
                return Err(error(
                    index + 1,
                    "diff-style - rows are not hashline payload; use + lines",
                ));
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
        return Err(error(index + 1, "expected PUT, CUT or a section header"));
    }
    Err(error(lines.len(), "expected *** End Patch"))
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
        .ok_or_else(|| error(index + 1, "operation outside a section"))?;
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
                return Err(error(index + 1, "CUT takes no payload lines"));
            }
            Op::Delete { start, end }
        }
    };
    section.ops.push(op);
    Ok(())
}

fn finish(sections: Vec<Section>, index: usize) -> Result<Patch, ParseError> {
    if sections.is_empty() {
        return Err(error(index + 1, "the patch has no file sections"));
    }
    let mut paths: Vec<&str> = Vec::new();
    for section in &sections {
        if section.ops.is_empty() {
            return Err(error(index + 1, "a section has no operations"));
        }
        if paths.contains(&section.path.as_str()) {
            return Err(error(index + 1, "duplicate file section"));
        }
        paths.push(&section.path);
    }
    Ok(Patch { sections })
}

fn parse_header(header: &str, index: usize) -> Result<Section, ParseError> {
    if header.is_empty() {
        return Err(error(index + 1, "empty section path"));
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
        return Err(error(index + 1, "empty section path"));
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
        .ok_or_else(|| error(index + 1, "expected PUT or CUT with an anchor"))?;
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
                .ok_or_else(|| error(index + 1, "PUT needs a trailing colon before its payload"))?;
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
        _ => Err(error(index + 1, "expected PUT or CUT")),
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
        return Err(error(index + 1, "inverted line range"));
    }
    if end > MAX_RANGE {
        return Err(error(index + 1, "line range over the 100000-line cap"));
    }
    Ok((start, end))
}

fn parse_number(text: &str, index: usize) -> Result<u64, ParseError> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) || text.starts_with('0') {
        return Err(error(index + 1, "expected a positive line number"));
    }
    text.parse::<u64>()
        .map_err(|_| error(index + 1, "line number too large"))
}

fn error(line: usize, detail: &str) -> ParseError {
    ParseError {
        line,
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    const EXAMPLE: &str = "*** Begin Patch\n\
         [src/foo.ts#1A2B]\n\
         PUT 12.=13:\n\
         +const x = 1;\n\
         +const y = 2;\n\
         PUT >20:\n\
         +// note\n\
         CUT 30.=31\n\
         *** End Patch\n";

    #[test]
    fn the_envelope_parses_sections_tags_and_ops() {
        let patch = parse(EXAMPLE).unwrap();
        assert_eq!(patch.sections.len(), 1);
        let section = &patch.sections[0];
        assert_eq!(section.path, "src/foo.ts");
        assert_eq!(section.tag.as_deref(), Some("1A2B"));
        assert_eq!(
            section.ops,
            vec![
                Op::Replace {
                    start: 12,
                    end: 13,
                    body: vec!["const x = 1;".into(), "const y = 2;".into()]
                },
                Op::InsertAfter {
                    line: Some(20),
                    body: vec!["// note".into()]
                },
                Op::Delete { start: 30, end: 31 },
            ]
        );
    }

    #[test]
    fn gap_inserts_bof_and_eof_parse() {
        let patch =
            parse("*** Begin Patch\n[a#0000]\nPUT <1:\n+first\nPUT >$:\n+last\n*** End Patch\n")
                .unwrap();
        assert_eq!(
            patch.sections[0].ops,
            vec![
                Op::InsertBefore {
                    line: 1,
                    body: vec!["first".into()]
                },
                Op::InsertAfter {
                    line: None,
                    body: vec!["last".into()]
                }
            ]
        );
    }

    #[test]
    fn an_empty_replace_body_lowers_to_a_delete() {
        let patch = parse("*** Begin Patch\n[a#0000]\nPUT 3:\n*** End Patch\n").unwrap();
        assert_eq!(patch.sections[0].ops, vec![Op::Delete { start: 3, end: 3 }]);
    }

    #[test]
    fn a_plus_payload_line_keeps_its_second_plus() {
        let patch = parse("*** Begin Patch\n[a#0000]\nPUT 1:\n++literal\n*** End Patch\n").unwrap();
        let Op::Replace { body, .. } = &patch.sections[0].ops[0] else {
            panic!("expected a replace");
        };
        assert_eq!(body, &vec!["+literal".to_owned()]);
    }

    #[test]
    fn failure_classes_are_named_by_line() {
        assert!(parse("not a patch").is_err());
        assert!(parse("*** Begin Patch\n*** End Patch\n").is_err());
        assert!(parse("*** Begin Patch\n[a#0000]\nPUT 5.=2:\n+x\n*** End Patch\n").is_err());
        assert!(parse("*** Begin Patch\n[a#0000]\nPUT 0:\n+x\n*** End Patch\n").is_err());
        assert!(parse("*** Begin Patch\n[a#0000]\nCUT 2\n+payload\n*** End Patch\n").is_err());
        assert!(parse("*** Begin Patch\n[a#0000]\nPUT 1:\n-diff row\n*** End Patch\n").is_err());
        assert!(
            parse("*** Begin Patch\n[a]\nPUT 1:\n+x\n[a]\nPUT 2:\n+y\n*** End Patch\n").is_err()
        );
        let missing_end = parse("*** Begin Patch\n[a#0000]\nPUT 1:\n+x\n");
        assert!(missing_end.is_err());
    }

    #[test]
    fn an_untagged_header_parses_with_no_tag() {
        let patch = parse("*** Begin Patch\n[a.txt]\nPUT 1:\n+x\n*** End Patch\n").unwrap();
        assert_eq!(patch.sections[0].tag, None);
        assert_eq!(patch.sections[0].path, "a.txt");
    }
}
