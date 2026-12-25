use std::fs;

use lh_e2e::fixtures::TestFixture;

fn prune_caches(fixture: &TestFixture, args: &[&str]) -> String {
    let output = fixture.run_lh(&[&["storage", "prune", "--caches"], args].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn the_sandbox_cache_is_kept_while_a_running_sandbox_uses_it() {
    let fixture = TestFixture::new("retention-caches");
    let sandbox_cache = fixture.roots().sandbox_cache_dir();
    let runtime = sandbox_cache.join("bin").join("runtime");
    let catalog = fixture.roots().mcp_catalog_cache_dir().join("server.json");
    let lock_path = sandbox_cache.join("active-sandboxes").join("lh-1-s.lock");
    for (path, bytes) in [(&runtime, 30_000), (&catalog, 2_048), (&lock_path, 0)] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }
    let lock = fs::File::open(&lock_path).unwrap();
    lock.try_lock().unwrap();

    for args in [vec!["--dry-run"], Vec::new()] {
        let report = prune_caches(&fixture, &args);
        assert!(report.contains("caches 2.0 KB"), "{report}");
        assert!(
            report.contains("sandbox cache kept because a running lh uses it"),
            "{report}"
        );
        assert!(runtime.is_file() && lock_path.is_file(), "{args:?}");
    }
    assert!(
        !catalog.exists(),
        "the MCP catalog is not used by a sandbox"
    );

    lock.unlock().unwrap();
    let report = prune_caches(&fixture, &[]);
    assert!(!report.contains("sandbox cache kept"), "{report}");
    assert!(!runtime.exists());
}
