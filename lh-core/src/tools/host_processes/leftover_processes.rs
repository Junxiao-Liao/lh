use std::{
    thread,
    time::{Duration, Instant},
};

use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System};

use super::{
    platform::{belongs_to_tree, is_running, kill_tree, request_exit},
    process_record::{ProcessRecord, RecordedTree},
};

const EXIT_GRACE: Duration = Duration::from_secs(2);
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(25);
const CLOCK_TOLERANCE_SECONDS: u64 = 5;

struct LeftoverTree<'a> {
    leader: u32,
    members: Vec<&'a Process>,
}

pub(crate) fn stop_leftover_processes() {
    let records = ProcessRecord::without_owner();
    if records.is_empty() {
        return;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let trees: Vec<LeftoverTree<'_>> = records
        .iter()
        .filter_map(|(recorded, _)| find_tree(recorded, &system))
        .collect();
    stop_trees(&trees);
}

fn find_tree<'a>(recorded: &RecordedTree, system: &'a System) -> Option<LeftoverTree<'a>> {
    let members: Vec<&Process> = system
        .processes()
        .values()
        .filter(|process| process.thread_kind().is_none())
        .filter(|process| belongs_to_tree(process, recorded.leader, system))
        .collect();
    let is_recorded_tree = !members.is_empty()
        && members
            .iter()
            .all(|process| matches_record(process, recorded));
    is_recorded_tree.then_some(LeftoverTree {
        leader: recorded.leader,
        members,
    })
}

fn matches_record(process: &Process, recorded: &RecordedTree) -> bool {
    let started_after_record =
        process.start_time() + CLOCK_TOLERANCE_SECONDS >= recorded.started_at_seconds;
    let started_with_record = process.pid().as_u32() != recorded.leader
        || process.start_time() <= recorded.started_at_seconds + CLOCK_TOLERANCE_SECONDS;
    let same_session = recorded.session.is_none_or(|session| {
        process
            .session_id()
            .is_some_and(|current| current.as_u32() == session)
    });
    started_after_record && started_with_record && same_session
}

fn stop_trees(trees: &[LeftoverTree<'_>]) {
    for tree in trees {
        request_exit(tree.leader, &tree.members);
    }
    let deadline = Instant::now() + EXIT_GRACE;
    while trees.iter().any(|tree| is_running(tree.leader)) && Instant::now() < deadline {
        thread::sleep(EXIT_POLL_INTERVAL);
    }
    for tree in trees.iter().filter(|tree| is_running(tree.leader)) {
        kill_tree(tree.leader, &tree.members);
    }
}
