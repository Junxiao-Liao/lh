use super::{
    patch_parse::{Op, Section},
    read_format::format_context,
    snapshots::Snapshot,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GuardFailure {
    NoSnapshot {
        path: String,
    },
    MissingTag {
        path: String,
    },
    StaleTag {
        path: String,
        old: String,
        current: String,
        context: String,
    },
    Unseen {
        path: String,
        line: u64,
        context: String,
    },
}

pub(crate) fn check(
    path: &str,
    snapshot: Option<&Snapshot>,
    section: &Section,
    live_text: &str,
    live_tag: &str,
) -> Result<(), GuardFailure> {
    let live_lines = crate::tools::files::lines(live_text);
    let Some(snapshot) = snapshot else {
        return Err(GuardFailure::NoSnapshot {
            path: path.to_owned(),
        });
    };
    let Some(bound) = section.tag.as_deref() else {
        return Err(GuardFailure::MissingTag {
            path: path.to_owned(),
        });
    };
    let anchors = anchor_lines(&section.ops);
    if bound != snapshot.tag || snapshot.text != live_text {
        return Err(GuardFailure::StaleTag {
            path: path.to_owned(),
            old: bound.to_owned(),
            current: live_tag.to_owned(),
            context: format_context(&live_lines, &anchors),
        });
    }
    if let Some(seen) = &snapshot.seen {
        for line in guarded_lines(&section.ops) {
            if !seen.contains(&line) {
                return Err(GuardFailure::Unseen {
                    path: path.to_owned(),
                    line,
                    context: format_context(&live_lines, &[line]),
                });
            }
        }
    }
    Ok(())
}

fn anchor_lines(ops: &[Op]) -> Vec<u64> {
    let mut anchors = Vec::new();
    for op in ops {
        match op {
            Op::Replace { start, end, .. } | Op::Delete { start, end } => {
                anchors.push(*start);
                anchors.push(*end);
            }
            Op::InsertBefore { line, .. } => anchors.push(*line),
            Op::InsertAfter {
                line: Some(line), ..
            } => anchors.push(*line),
            Op::InsertAfter { line: None, .. } => {}
        }
    }
    anchors
}

fn guarded_lines(ops: &[Op]) -> Vec<u64> {
    let mut guarded = Vec::new();
    for op in ops {
        match op {
            Op::Replace { start, end, .. } | Op::Delete { start, end } => {
                guarded.extend(*start..=*end);
            }
            Op::InsertBefore { line, .. } if *line > 1 => guarded.push(*line),
            Op::InsertAfter {
                line: Some(line), ..
            } => guarded.push(*line),
            _ => {}
        }
    }
    guarded
}
