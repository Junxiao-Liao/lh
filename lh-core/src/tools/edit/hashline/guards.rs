use super::{
    patch_parse::{Op, Section},
    read_format::format_context,
    snapshots::Snapshot,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuardFailure {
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

/// The tag and seen-line guards: a patch binds to a retained snapshot, and
/// every anchored line must have been displayed by a read.
pub fn check(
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::edit::hashline::{patch_parse::parse, snapshots::EditSnapshots};
    use std::{collections::BTreeSet, path::Path};

    fn section(input: &str) -> Section {
        let mut patch = parse(input).unwrap();
        patch.sections.remove(0)
    }

    #[test]
    fn a_bound_tag_and_seen_lines_pass() {
        let snapshots = EditSnapshots::new();
        let text = "a\nb\nc\n";
        let value = snapshots.record_read(Path::new("/w/f"), text, BTreeSet::from([1, 2, 3]));
        let snapshot = snapshots.head(Path::new("/w/f")).unwrap();
        let section = section(&format!(
            "*** Begin Patch\n[f#{value}]\nPUT 2:\n+B\n*** End Patch\n"
        ));
        assert!(check("f", Some(&snapshot), &section, "a\nb\nc\n", &value).is_ok());
    }

    #[test]
    fn missing_snapshot_missing_tag_and_stale_tag_are_distinct_failures() {
        let bound = section("*** Begin Patch\n[f#AB12]\nPUT 2:\n+B\n*** End Patch\n");
        assert!(matches!(
            check("f", None, &bound, "a\nb\nc\n", "CD34").unwrap_err(),
            GuardFailure::NoSnapshot { .. }
        ));
        let snapshots = EditSnapshots::new();
        snapshots.record_read(Path::new("/w/f"), "a\nb\nc\n", BTreeSet::from([1, 2, 3]));
        let snapshot = snapshots.head(Path::new("/w/f")).unwrap();
        let untagged = section("*** Begin Patch\n[f]\nPUT 2:\n+B\n*** End Patch\n");
        assert!(matches!(
            check("f", Some(&snapshot), &untagged, "a\nb\nc\n", &snapshot.tag).unwrap_err(),
            GuardFailure::MissingTag { .. }
        ));
        assert!(matches!(
            check("f", Some(&snapshot), &bound, "a\nb\nc\n", "CD34").unwrap_err(),
            GuardFailure::StaleTag { .. }
        ));
    }

    #[test]
    fn an_unseen_anchor_is_revealed_and_bof_inserts_are_unguarded() {
        let snapshots = EditSnapshots::new();
        let value = snapshots.record_read(Path::new("/w/f"), "a\nb\nc\n", BTreeSet::from([1]));
        let snapshot = snapshots.head(Path::new("/w/f")).unwrap();
        let unseen = section(&format!(
            "*** Begin Patch\n[f#{value}]\nPUT 2:\n+B\n*** End Patch\n"
        ));
        let failure = check("f", Some(&snapshot), &unseen, "a\nb\nc\n", &value).unwrap_err();
        let GuardFailure::Unseen { line, context, .. } = failure else {
            panic!("expected an unseen rejection");
        };
        assert_eq!(line, 2);
        assert!(context.contains("2:b"));
        let bof = section(&format!(
            "*** Begin Patch\n[f#{value}]\nPUT <1:\n+first\n*** End Patch\n"
        ));
        assert!(check("f", Some(&snapshot), &bof, "a\nb\nc\n", &value).is_ok());
    }
}
