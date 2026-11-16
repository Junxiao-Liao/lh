#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::theme::{TOKEN_NAMES, active_theme, builtin, parse_theme};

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
fn a_malformed_theme_falls_back_visibly() {
    let dir = std::env::temp_dir().join(format!("lh-theme-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".agents/themes")).unwrap();
    std::fs::write(dir.join(".agents/themes/broken.toml"), "this is not toml {{{").unwrap();
    let (theme, diagnostic) = active_theme(&dir, "broken");
    assert_eq!(theme.name, "dark");
    assert!(diagnostic.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_theme_falls_back_to_dark() {
    let dir = std::env::temp_dir().join(format!("lh-theme-missing-{}", std::process::id()));
    let (theme, diagnostic) = active_theme(&dir, "no-such-theme");
    assert_eq!(theme.name, "dark");
    assert!(diagnostic.is_some());
}