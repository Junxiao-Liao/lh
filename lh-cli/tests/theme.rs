#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_cli::app::run::{refresh_theme_from_config, write_config_key};
use lh_cli::theme::{TOKEN_NAMES, ThemeKey, active_theme, available_themes, builtin, parse_theme};
use lh_core::{KeyEntry, TimestampMs, WriteScope, bootstrap, ensure_state_tree};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

fn temp_workspace() -> (PathBuf, PathBuf) {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let serial = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!(
        "lh-theme-test-{}-{time}-{serial}",
        std::process::id()
    ));
    let root = base.join("project");
    let home = base.join("home");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&home).unwrap();
    ensure_state_tree(&root).unwrap();
    (root, home)
}

fn valid_theme_file() -> String {
    let mut text = String::new();
    for token in TOKEN_NAMES {
        text.push_str(&format!("{token} = \"#ffffff\"\n"));
    }
    text
}

#[test]
fn the_builtins_cover_the_required_names() {
    for name in ["dark", "light", "high-contrast", "16-color"] {
        assert!(builtin(name).is_some(), "{name} must be built in");
    }
    assert_eq!(builtin("dark").unwrap().name, "dark");
}

#[test]
fn a_complete_theme_file_parses() {
    let theme = parse_theme("custom", &valid_theme_file()).unwrap();
    assert_eq!(theme.name, "custom");
}

#[test]
fn a_missing_token_is_an_error() {
    let mut text = valid_theme_file();
    text = text.replace("accent = \"#ffffff\"\n", "");
    let error = parse_theme("custom", &text).unwrap_err();
    assert!(error.contains("accent"), "{error}");
}

#[test]
fn an_invalid_color_is_an_error() {
    let text = valid_theme_file().replace("accent = \"#ffffff\"", "accent = \"not-a-color\"");
    let error = parse_theme("custom", &text).unwrap_err();
    assert!(error.contains("accent"), "{error}");
}

#[test]
fn a_malformed_theme_falls_back_visibly_and_is_omitted_from_available_themes() {
    let (root, _) = temp_workspace();
    fs::create_dir_all(root.join(".agents/themes")).unwrap();
    fs::write(root.join(".agents/themes/broken.toml"), "this is not toml {{{").unwrap();
    fs::write(root.join(".agents/themes/custom.toml"), valid_theme_file()).unwrap();

    let (theme, diagnostic) = active_theme(&root, "broken");
    assert_eq!(theme.name, "dark");
    assert!(diagnostic.is_some());

    let names = available_themes(&root);
    assert!(names.contains(&"custom".to_owned()));
    assert!(!names.contains(&"broken".to_owned()));

    let _ = fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn an_unknown_theme_falls_back_to_dark() {
    let (root, _) = temp_workspace();
    let (theme, diagnostic) = active_theme(&root, "no-such-theme");
    assert_eq!(theme.name, "dark");
    assert!(diagnostic.is_some());
    let _ = fs::remove_dir_all(root.parent().unwrap());
}

#[tokio::test]
async fn changing_theme_through_config_updates_live_theme_and_rejects_bad_themes() {
    let (root, home) = temp_workspace();
    fs::create_dir_all(root.join(".agents/themes")).unwrap();
    fs::write(root.join(".agents/themes/ocean.toml"), valid_theme_file()).unwrap();
    fs::write(root.join(".agents/themes/broken.toml"), "not valid {{{").unwrap();

    let project = bootstrap::open_project_database(&root);
    let user = bootstrap::open_user_database(&home);
    let mut writer = bootstrap::open_configuration_writer(
        project,
        user,
        vec![KeyEntry::of::<ThemeKey>()],
    )
    .await
    .unwrap();

    let mut state = common::test_state();
    assert_eq!(state.theme.name, "dark");

    write_config_key(&mut writer, &root, "theme", "light", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();
    refresh_theme_from_config(&mut state, &root, writer.configuration());
    assert_eq!(state.theme.name, "light");

    write_config_key(&mut writer, &root, "theme", "ocean", WriteScope::Project, TimestampMs(2))
        .await
        .unwrap();
    refresh_theme_from_config(&mut state, &root, writer.configuration());
    assert_eq!(state.theme.name, "ocean");

    for bad in ["no-such-theme", "broken", "../escape"] {
        let result = write_config_key(&mut writer, &root, "theme", bad, WriteScope::Project, TimestampMs(3)).await;
        assert!(result.is_err(), "{bad} must be rejected");
        assert_eq!(ThemeKey::resolve(writer.configuration()), "ocean");
    }

    writer.reset("theme", WriteScope::Project).await.unwrap();
    refresh_theme_from_config(&mut state, &root, writer.configuration());
    assert_eq!(state.theme.name, "dark");

    let _ = fs::remove_dir_all(root.parent().unwrap());
}
