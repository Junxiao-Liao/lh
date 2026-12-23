use std::{collections::HashMap, fs, path::Path};

use super::{UpdateFixture, build_archive, current_asset_name, sha256_hex, target_binary_name};

fn seed_legacy_tools(ext_dir: &Path) {
    let legacy_dir = ext_dir.join("legacy-tools");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::write(
        legacy_dir.join("extension.toml"),
        concat!(
            "name = \"legacy-tools\"\nversion = \"0.1.0\"\n",
            "description = \"Locally installed legacy extension\"\n",
            "entry = \"main.lua\"\nprimitives = []\nkinds = []\n",
        ),
    )
    .unwrap();
    fs::write(legacy_dir.join("main.lua"), "return {}\n").unwrap();
}

#[test]
fn update_refreshes_official_extensions_and_respects_removals_and_edits() {
    let fixture_a = UpdateFixture::new("official-current");
    let roots_a = fixture_a.roots();
    let data_dir_a = roots_a.data_dir().to_path_buf();
    let legacy_ext_dir_a = data_dir_a.join("extensions");
    fs::create_dir_all(&legacy_ext_dir_a).unwrap();
    let legacy_sentinel_a = data_dir_a.join(".official-extensions-seeded");
    fs::write(&legacy_sentinel_a, "1\nlegacy-tools\n").unwrap();
    seed_legacy_tools(&legacy_ext_dir_a);
    let openai_dir = legacy_ext_dir_a.join("openai");
    fs::create_dir_all(&openai_dir).unwrap();
    let edited_openai = concat!(
        "name = \"openai\"\nversion = \"0.1.0\"\n",
        "description = \"Custom local OpenAI description\"\n",
        "primitives = []\nkinds = []\n",
    );
    fs::write(openai_dir.join("extension.toml"), edited_openai).unwrap();

    let current_ver = lh_e2e::lh_version();
    let mut routes_a = HashMap::new();
    routes_a.insert(
        "/api".to_owned(),
        (
            200,
            format!(
                r#"[{{"tag_name":"{current_ver}","draft":false,"published_at":"2026-11-29T01:00:00Z"}}]"#
            )
            .into_bytes(),
        ),
    );
    let server_a = lh_e2e::mock_llm::StaticReleaseServer::start(routes_a);
    let api_url_a = format!("{}/api", server_a.base_url());
    let dl_url_a = format!("{}/dl", server_a.base_url());
    let target_bin_a = fixture_a.bin_dir.join(target_binary_name());
    fs::write(&target_bin_a, b"current-lh-binary").unwrap();

    let check = fixture_a
        .command(&["update", "--check"])
        .env("LH_RELEASE_API_URL", &api_url_a)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url_a)
        .env("LH_UPDATE_TARGET_BIN", &target_bin_a)
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let migrated_ext_dir_a = roots_a.global_extensions_dir();
    assert!(
        migrated_ext_dir_a.join("legacy-tools/main.lua").is_file()
            || legacy_ext_dir_a.join("legacy-tools/main.lua").is_file()
    );

    let current_update = fixture_a
        .command(&["update"])
        .env("LH_RELEASE_API_URL", &api_url_a)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url_a)
        .env("LH_UPDATE_TARGET_BIN", &target_bin_a)
        .output()
        .unwrap();
    assert!(
        current_update.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&current_update.stderr)
    );
    let current_out = String::from_utf8_lossy(&current_update.stdout);
    assert!(
        fs::read_to_string(migrated_ext_dir_a.join("legacy-tools/extension.toml"))
            .unwrap()
            .contains("entry = \"main.lua\"")
    );
    assert!(!migrated_ext_dir_a.join("web_search").exists());
    assert_eq!(
        fs::read_to_string(migrated_ext_dir_a.join("openai/extension.toml")).unwrap(),
        edited_openai
    );
    assert!(
        current_out.contains("openai"),
        "expected skipped openai notice in:\n{current_out}"
    );
    assert!(
        fs::read_to_string(roots_a.official_extensions_state_file())
            .unwrap()
            .trim_start()
            .starts_with('{')
    );

    let fixture_b = UpdateFixture::new("official-upgrade");
    let roots_b = fixture_b.roots();
    let data_dir_b = roots_b.data_dir().to_path_buf();
    let legacy_ext_dir_b = data_dir_b.join("extensions");
    fs::create_dir_all(&legacy_ext_dir_b).unwrap();
    fs::write(
        data_dir_b.join(".official-extensions-seeded"),
        "legacy-tools\n",
    )
    .unwrap();
    seed_legacy_tools(&legacy_ext_dir_b);

    let target_bin_b = fixture_b.bin_dir.join(target_binary_name());
    fs::write(&target_bin_b, b"original-lh-binary").unwrap();
    let real_bin_bytes = fs::read(lh_e2e::lh_bin()).unwrap();
    let asset = current_asset_name();
    let archive = build_archive(&real_bin_bytes, &fixture_b.base);
    let sha = sha256_hex(&archive);

    let mut routes_b = HashMap::new();
    routes_b.insert(
        "/api".to_owned(),
        (
            200,
            br#"[{"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"}]"#
                .to_vec(),
        ),
    );
    routes_b.insert(
        "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
        (200, format!("{sha}  {asset}\n").into_bytes()),
    );
    routes_b.insert(format!("/dl/9.9.9/{asset}"), (200, archive));
    let server_b = lh_e2e::mock_llm::StaticReleaseServer::start(routes_b);
    let upgrade = fixture_b
        .command(&["update"])
        .env("LH_RELEASE_API_URL", format!("{}/api", server_b.base_url()))
        .env(
            "LH_RELEASE_DOWNLOAD_URL",
            format!("{}/dl", server_b.base_url()),
        )
        .env("LH_UPDATE_TARGET_BIN", &target_bin_b)
        .output()
        .unwrap();
    assert!(
        upgrade.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&upgrade.stderr)
    );
    assert!(String::from_utf8_lossy(&upgrade.stderr).contains("[5/5]"));
    assert!(
        fs::read_to_string(
            roots_b
                .global_extensions_dir()
                .join("legacy-tools/extension.toml")
        )
        .unwrap()
        .contains("entry = \"main.lua\"")
    );
}
