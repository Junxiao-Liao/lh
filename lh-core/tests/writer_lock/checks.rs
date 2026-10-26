use std::{fs, path::Path};

use crate::harness::{ChildProcess, Fixture, wait_for};
use lh_core::writer_lock::{LockError, OwnerGuard, WriterLock};

pub(crate) type Check<'a> = (&'a str, fn() -> Result<(), String>);

pub(crate) const CHECKS: [Check<'static>; 7] = [
    (
        "guard drop releases ownership",
        guard_drop_releases_ownership,
    ),
    (
        "second acquire in the same process is busy",
        second_acquire_in_the_same_process_is_busy,
    ),
    (
        "another session lock is independent",
        another_session_lock_is_independent,
    ),
    (
        "two processes yield one owner",
        two_processes_yield_one_owner,
    ),
    (
        "killed ownership is recoverable",
        killed_ownership_is_recoverable,
    ),
    (
        "obsolete release cannot unlock a new owner",
        obsolete_release_cannot_unlock_new_owner,
    ),
    (
        "concurrent recovery yields exactly one owner",
        concurrent_recovery_yields_exactly_one_owner,
    ),
];

fn acquire(lock: &WriterLock) -> Result<OwnerGuard, String> {
    lock.try_acquire().map_err(|error| error.to_string())
}

fn expect_busy(lock: &WriterLock) -> Result<(), String> {
    match lock.try_acquire() {
        Err(LockError::Busy { .. }) => Ok(()),
        Ok(_) => Err("expected busy, acquired instead".into()),
        Err(other) => Err(format!("expected busy, got: {other}")),
    }
}

fn read_signal(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| error.to_string())
}

fn guard_drop_releases_ownership() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    acquire(&lock)?.release();
    acquire(&lock).map(|_| ())
}

fn second_acquire_in_the_same_process_is_busy() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    let guard = acquire(&lock)?;
    let result = expect_busy(&lock);
    drop(guard);
    result
}

fn another_session_lock_is_independent() -> Result<(), String> {
    let fixture = Fixture::new();
    let held = fixture.lock("session-a");
    let _guard = acquire(&held)?;
    acquire(&fixture.lock("session-b")).map(|_| ())
}

fn two_processes_yield_one_owner() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    let mut child = ChildProcess::spawn(&fixture, "hold", "session-a", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    let result = expect_busy(&lock);
    child.stop();
    result
}

fn killed_ownership_is_recoverable() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    let mut child = ChildProcess::spawn(&fixture, "hold", "session-a", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    expect_busy(&lock)?;
    child.stop();
    acquire(&lock).map(|_| ())
}

fn obsolete_release_cannot_unlock_new_owner() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    let mut old = ChildProcess::spawn(&fixture, "release", "session-a", "old-holder");
    wait_for(&fixture.signal("old-holder/ready"), "old holder ready");
    expect_busy(&lock)?;
    fs::write(fixture.signal("old-holder/release-now"), b"").map_err(|error| error.to_string())?;
    wait_for(
        &fixture.signal("old-holder/released"),
        "old holder released",
    );
    let guard = acquire(&lock)?;
    fs::write(fixture.signal("old-holder/attempt-now"), b"").map_err(|error| error.to_string())?;
    wait_for(
        &fixture.signal("old-holder/reattempt"),
        "obsolete re-attempt outcome",
    );
    let reattempt = read_signal(&fixture.signal("old-holder/reattempt"))?;
    if reattempt != "busy" {
        return Err(format!(
            "obsolete holder re-acquired ownership: {reattempt}"
        ));
    }
    expect_busy(&lock)?;
    let mut probe = ChildProcess::spawn(&fixture, "race", "session-a", "probe");
    wait_for(&fixture.signal("probe/result"), "probe result");
    let probe_outcome = read_signal(&fixture.signal("probe/result"))?;
    probe.stop();
    old.stop();
    guard.release();
    if probe_outcome != "busy" {
        return Err(format!(
            "obsolete holder unlocked the new owner: probe saw {probe_outcome}"
        ));
    }
    let mut next = ChildProcess::spawn(&fixture, "race", "session-a", "next-owner");
    wait_for(&fixture.signal("next-owner/result"), "next owner result");
    let next_outcome = read_signal(&fixture.signal("next-owner/result"))?;
    next.stop();
    if next_outcome != "owned" {
        return Err(format!("next owner could not acquire: {next_outcome}"));
    }
    Ok(())
}

fn concurrent_recovery_yields_exactly_one_owner() -> Result<(), String> {
    let fixture = Fixture::new();
    let lock = fixture.lock("session-a");
    let mut holder = ChildProcess::spawn(&fixture, "hold", "session-a", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    expect_busy(&lock)?;
    holder.stop();
    let mut racers = Vec::new();
    for index in 0..4 {
        racers.push(ChildProcess::spawn(
            &fixture,
            "race",
            "session-a",
            &format!("racer-{index}"),
        ));
    }
    let mut owners = 0;
    for index in 0..4 {
        wait_for(
            &fixture.signal(&format!("racer-{index}/result")),
            "racer result",
        );
        match read_signal(&fixture.signal(&format!("racer-{index}/result")))?.as_str() {
            "owned" => owners += 1,
            "busy" => {}
            other => return Err(format!("unexpected racer outcome: {other:?}")),
        }
    }
    for racer in &mut racers {
        racer.stop();
    }
    if owners == 1 {
        Ok(())
    } else {
        Err(format!(
            "expected exactly one owner after recovery, found {owners}"
        ))
    }
}
