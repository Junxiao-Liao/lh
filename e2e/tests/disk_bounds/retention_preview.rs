use std::{fs, path::Path};

use lh_e2e::fixtures::{TestFixture, days_ago_ms};
use regex::Regex;

fn prune(fixture: &TestFixture, args: &[&str]) -> String {
    let output = fixture.run_lh(&[&["storage", "prune"], args].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn amounts(report: &str) -> Vec<String> {
    Regex::new(r"[0-9.]+( [KMG]?B)?")
        .unwrap()
        .find_iter(report)
        .map(|amount| amount.as_str().to_owned())
        .collect()
}

fn write_file(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

async fn project_with_something_of_everything_to_remove(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture
        .configure_key_async("storage.max_session_age_days", "90")
        .await;
    fixture.seed_session("s-current", days_ago_ms(1)).await;
    fixture.seed_session("s-expired", days_ago_ms(120)).await;
    fixture
        .seed_child_session("s-expired-child", "s-expired", days_ago_ms(120))
        .await;
    write_file(
        &fixture.session_output_dir("s-expired").join("build.log"),
        50_000,
    );
    write_file(
        &fixture
            .session_output_dir("s-expired-child")
            .join("search.log"),
        20_000,
    );
    let abandoned = fixture.roots().staging_dir().join("1-abandoned");
    write_file(&abandoned.join(".lock"), 0);
    write_file(&abandoned.join("archive.tar.gz"), 300_000);
    write_file(
        &fixture.roots().sandbox_cache_dir().join("image.bin"),
        70_000,
    );
    fixture
}

#[tokio::test]
async fn a_dry_run_reports_exactly_what_the_real_run_removes() {
    for (tag, args) in [
        ("retention-preview", Vec::new()),
        ("retention-preview-caches", vec!["--caches"]),
    ] {
        let fixture = project_with_something_of_everything_to_remove(tag).await;
        let abandoned = fixture.roots().staging_dir().join("1-abandoned");
        let in_use = fixture.roots().staging_dir().join("2-in-use");
        write_file(&in_use.join("archive.tar.gz"), 900_000);
        let lock = fs::File::create(in_use.join(".lock")).unwrap();
        lock.try_lock().unwrap();

        let preview = prune(&fixture, &[args.as_slice(), &["--dry-run"]].concat());
        assert!(abandoned.is_dir(), "a dry run removes nothing");
        assert!(
            preview.contains("sessions 1, subagent sessions 1")
                && preview.contains("leftover downloads 293.0 KB"),
            "{preview}"
        );

        let pruned = prune(&fixture, &args);
        assert_eq!(amounts(&preview), amounts(&pruned), "{preview}\n{pruned}");
        assert!(!abandoned.exists());
        assert!(in_use.is_dir(), "a staging directory in use stays");
    }
}
