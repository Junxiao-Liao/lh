use lh_e2e::failure_details::ShownCommand;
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

fn verify_current_version_refresh_respects_edits_and_removals() {
    let fixture = UpdateFixture::new("official-current");
    let roots = fixture.roots();
    let data_dir = roots.data_dir().to_path_buf();
    let legacy_ext_dir = data_dir.join("extensions");
    fs::create_dir_all(&legacy_ext_dir).unwrap();
    let legacy_sentinel = data_dir.join(".official-extensions-seeded");
    fs::write(&legacy_sentinel, "1\nlegacy-tools\n").unwrap();
    seed_legacy_tools(&legacy_ext_dir);
    let openai_dir = legacy_ext_dir.join("openai");
    fs::create_dir_all(&openai_dir).unwrap();
    let edited_openai = concat!(
        "name = \"openai\"\nversion = \"0.1.0\"\n",
        "description = \"Custom local OpenAI description\"\n",
        "primitives = []\nkinds = []\n",
    );
    fs::write(openai_dir.join("extension.toml"), edited_openai).unwrap();

    let current_ver = lh_e2e::lh_version();
    let mut routes = HashMap::new();
    routes.insert(
        "/api".to_owned(),
        (
            200,
            format!(
                r#"[{{"tag_name":"{current_ver}","draft":false,"published_at":"2026-11-29T01:00:00Z"}}]"#
            )
            .into_bytes(),
        ),
    );
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let api_url = format!("{}/api", server.base_url());
    let dl_url = format!("{}/dl", server.base_url());
    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"current-lh-binary").unwrap();

    let check = fixture
        .command(&["update", "--check"])
        .env("LH_RELEASE_API_URL", &api_url)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .env("LH_UPDATE_TARGET_BIN", &target_bin)
        .shown_output()
        .unwrap();
    assert!(
        check.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    let migrated_ext_dir = roots.global_extensions_dir();
    assert!(
        migrated_ext_dir.join("legacy-tools/main.lua").is_file()
            || legacy_ext_dir.join("legacy-tools/main.lua").is_file()
    );

    let current_update = fixture
        .command(&["update"])
        .env("LH_RELEASE_API_URL", &api_url)
        .env("LH_RELEASE_DOWNLOAD_URL", &dl_url)
        .env("LH_UPDATE_TARGET_BIN", &target_bin)
        .shown_output()
        .unwrap();
    assert!(
        current_update.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&current_update.stderr)
    );
    let current_out = String::from_utf8_lossy(&current_update.stdout);
    assert!(
        fs::read_to_string(migrated_ext_dir.join("legacy-tools/extension.toml"))
            .unwrap()
            .contains("entry = \"main.lua\"")
    );
    assert!(!migrated_ext_dir.join("web_search").exists());
    assert_eq!(
        fs::read_to_string(migrated_ext_dir.join("openai/extension.toml")).unwrap(),
        edited_openai
    );
    assert!(
        current_out.contains("openai"),
        "expected skipped openai notice in:\n{current_out}"
    );
    assert!(
        fs::read_to_string(roots.official_extensions_state_file())
            .unwrap()
            .trim_start()
            .starts_with('{')
    );
}

fn verify_upgrade_refreshes_official_extensions() {
    let fixture = UpdateFixture::new("official-upgrade");
    let roots = fixture.roots();
    let data_dir = roots.data_dir().to_path_buf();
    let legacy_ext_dir = data_dir.join("extensions");
    fs::create_dir_all(&legacy_ext_dir).unwrap();
    fs::write(
        data_dir.join(".official-extensions-seeded"),
        "legacy-tools\n",
    )
    .unwrap();
    seed_legacy_tools(&legacy_ext_dir);

    let target_bin = fixture.bin_dir.join(target_binary_name());
    fs::write(&target_bin, b"original-lh-binary").unwrap();
    let real_bin_bytes = fs::read(lh_e2e::lh_bin()).unwrap();
    let asset = current_asset_name();
    let archive = build_archive(&real_bin_bytes, &fixture.base);
    let sha = sha256_hex(&archive);

    let mut routes = HashMap::new();
    routes.insert(
        "/api".to_owned(),
        (
            200,
            br#"[{"tag_name":"9.9.9","draft":false,"published_at":"2026-11-29T01:00:00Z"}]"#
                .to_vec(),
        ),
    );
    routes.insert(
        "/dl/9.9.9/SHA256SUMS.txt".to_owned(),
        (200, format!("{sha}  {asset}\n").into_bytes()),
    );
    routes.insert(format!("/dl/9.9.9/{asset}"), (200, archive));
    let server = lh_e2e::mock_llm::StaticReleaseServer::start(routes);
    let upgrade = fixture
        .command(&["update"])
        .env("LH_RELEASE_API_URL", format!("{}/api", server.base_url()))
        .env(
            "LH_RELEASE_DOWNLOAD_URL",
            format!("{}/dl", server.base_url()),
        )
        .env("LH_UPDATE_TARGET_BIN", &target_bin)
        .shown_output()
        .unwrap();
    assert!(
        upgrade.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&upgrade.stderr)
    );
    assert!(String::from_utf8_lossy(&upgrade.stderr).contains("[5/5]"));
    assert!(
        fs::read_to_string(
            roots
                .global_extensions_dir()
                .join("legacy-tools/extension.toml")
        )
        .unwrap()
        .contains("entry = \"main.lua\"")
    );
}

#[test]
fn update_refreshes_official_extensions_and_respects_removals_and_edits() {
    verify_current_version_refresh_respects_edits_and_removals();
    verify_upgrade_refreshes_official_extensions();
}
