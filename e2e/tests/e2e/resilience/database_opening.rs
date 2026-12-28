use std::{
    fs::{self, File},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use lh_e2e::{fixtures::TestFixture, process::ChildGuard, pty::wait_for};

#[test]
fn opening_a_database_respects_a_lock_file_that_was_replaced() {
    let fixture = TestFixture::new("replaced-lock-file");
    fixture.configure_model_blocking("mock/m1");
    let lock_path = fixture.global_config_db().with_extension("db.open.lock");
    let first_lock = File::create(&lock_path).unwrap();
    first_lock.lock().unwrap();

    let mut command = fixture.command(&["ext", "list"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut lh = ChildGuard::spawn(command).unwrap();
    thread::sleep(Duration::from_millis(500));
    assert!(
        lh.try_wait().unwrap().is_none(),
        "lh opened the database while it was locked"
    );

    let replacement_path = lock_path.with_extension("replacement");
    let second_lock = File::create(&replacement_path).unwrap();
    second_lock.lock().unwrap();
    fs::rename(&replacement_path, &lock_path).unwrap();
    first_lock.unlock().unwrap();
    thread::sleep(Duration::from_millis(500));
    assert!(
        lh.try_wait().unwrap().is_none(),
        "lh took the lock on a file that is no longer in place"
    );
    assert!(
        lock_path.exists(),
        "lh deleted the lock file of another process"
    );

    second_lock.unlock().unwrap();
    lh.wait().unwrap();
    assert!(!lock_path.exists(), "the lock file was left behind");
}

#[test]
fn a_damaged_configuration_database_is_reported_at_once_with_its_cause() {
    let fixture = TestFixture::new("damaged-configuration");
    fixture.configure_model_blocking("mock/m1");
    let database = fixture.global_config_db();
    for sidecar in ["db-wal", "db-shm"] {
        let _ = fs::remove_file(database.with_extension(sidecar));
    }
    fs::write(&database, "this is not a database ".repeat(1000)).unwrap();

    let started = Instant::now();
    let output = fixture.run_lh(&["ext", "list"]);
    let elapsed = started.elapsed();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success());
    assert!(
        errors.contains("open the database in") && errors.contains("config.db"),
        "{errors}"
    );
    assert_eq!(
        errors.matches("file is not a database").count(),
        1,
        "{errors}"
    );
    assert!(!errors.contains("busy"), "{errors}");
    assert!(
        elapsed < Duration::from_secs(4),
        "took {elapsed:?}: {errors}"
    );
}

#[test]
fn a_database_in_use_by_an_older_version_is_left_alone() {
    let fixture = TestFixture::new("older-version-running");
    fixture.configure_model_blocking("mock/m1");
    let coordination = fixture.global_config_db().with_extension("db-tshm");
    let older_version = File::create(&coordination).unwrap();
    lock_like_an_older_version(&older_version);

    let refused = fixture.run_lh(&["ext", "list"]);
    let errors = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!refused.status.success());
    assert!(errors.contains("an older lh is still using"), "{errors}");

    drop(older_version);
    let started = fixture.run_lh(&["ext", "list"]);
    assert!(started.status.success(), "{started:?}");
    assert!(!coordination.exists());
}

#[cfg(unix)]
fn lock_like_an_older_version(coordination: &File) {
    rustix::fs::fcntl_lock(
        coordination,
        rustix::fs::FlockOperation::NonBlockingLockExclusive,
    )
    .unwrap();
}

#[cfg(windows)]
fn lock_like_an_older_version(coordination: &File) {
    coordination.try_lock().unwrap();
}

#[test]
fn an_older_version_cannot_open_the_databases_of_a_running_one() {
    let fixture = TestFixture::new("older-version-kept-out");
    fixture.configure_model_blocking("mock/m1");
    let older_opening_lock = fixture.global_config_db().with_extension("db.init.lock");
    let mut running = fixture.spawn_tui_with_args(&[], &[], 100, 30);
    wait_for(&mut running, "lh");
    let opening = File::open(&older_opening_lock).unwrap();
    assert!(matches!(
        opening.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    running.kill();
    let deadline = Instant::now() + Duration::from_secs(5);
    while opening.try_lock().is_err() {
        assert!(Instant::now() < deadline, "the lock outlives lh");
        thread::sleep(Duration::from_millis(20));
    }
}
