//! The catalog fetch populates the cache, the cache serves offline, an
//! unreachable catalog with no cache fails naming the provider, a malformed
//! entry is skipped, an unknown reader fails by name, and an extension reader
//! parses a body it is handed without performing a request and serves its
//! cached entries offline.

use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use lh_core::{
    bootstrap::{
        build_catalog_fetcher, load_extensions, open_project_database, open_user_database,
    },
    testing::extensions::FailClosedTrust,
    testing::provider::{AuthEntry, ProviderDeclaration},
    testing::store::TimestampMs,
};

use super::{
    stub::{StubResponse, StubServer},
    temp_home,
};

fn declaration(catalog_url: String, reader: &str) -> ProviderDeclaration {
    ProviderDeclaration {
        id: "acme".to_owned(),
        base_url: "https://api.example/v1".to_owned(),
        format: "chat-completions".to_owned(),
        catalog_url: Some(catalog_url),
        catalog_reader: Some(reader.to_owned()),
        models: Vec::new(),
        auth: AuthEntry::api_key(),
        extra_headers: Vec::new(),
    }
}

fn empty_extensions() -> lh_core::testing::extensions::LoadedExtensions {
    lh_core::testing::extensions::LoadedExtensions {
        extensions: Vec::new(),
        errors: Vec::new(),
    }
}

#[tokio::test]
async fn a_fetch_populates_the_cache_and_serves_offline() {
    let home = temp_home();
    let user = open_user_database(&home);
    let server = StubServer::start(|_| {
        StubResponse::json(r#"{"data":[{"id":"m1","context_length":8192},{"id":"m2"}]}"#)
    });
    let decl = declaration(format!("{}/models", server.base_url()), "openai-list");
    let fetcher = build_catalog_fetcher(&user, &empty_extensions());

    let entries = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].context_window, Some(8192));

    drop(server);
    let offline = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(2))
        .await
        .unwrap();
    assert_eq!(offline.len(), 2);
}

#[tokio::test]
async fn an_unreachable_catalog_with_no_cache_fails_naming_the_provider() {
    let home = temp_home();
    let user = open_user_database(&home);
    let decl = declaration("http://127.0.0.1:1/models".to_owned(), "openai-list");
    let fetcher = build_catalog_fetcher(&user, &empty_extensions());
    let error = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("acme"));
}

#[tokio::test]
async fn an_unknown_reader_fails_by_name() {
    let home = temp_home();
    let user = open_user_database(&home);
    let server = StubServer::start(|_| StubResponse::json(r#"{"data":[{"id":"m1"}]}"#));
    let decl = declaration(format!("{}/models", server.base_url()), "no-such-reader");
    let fetcher = build_catalog_fetcher(&user, &empty_extensions());
    let error = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("no-such-reader"));
}

#[tokio::test]
async fn a_malformed_entry_is_skipped_not_fatal() {
    let home = temp_home();
    let user = open_user_database(&home);
    let server = StubServer::start(|_| {
        StubResponse::json(r#"{"data":[{"id":"good"},{"name":"no id"},"bad"]}"#)
    });
    let decl = declaration(format!("{}/models", server.base_url()), "openai-list");
    let fetcher = build_catalog_fetcher(&user, &empty_extensions());
    let entries = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "good");
}

#[tokio::test]
async fn the_subscription_shape_is_read_by_the_core_reader() {
    let home = temp_home();
    let user = open_user_database(&home);
    let server = StubServer::start(|_| {
        StubResponse::json(r#"{"models":[{"slug":"gpt-6-luna","display_name":"Luna"}]}"#)
    });
    let decl = declaration(format!("{}/models", server.base_url()), "openai-list");
    let fetcher = build_catalog_fetcher(&user, &empty_extensions());
    let entries = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    assert_eq!(entries[0].id, "gpt-6-luna");
}

async fn load_acme_reader_extension(
    home: &Path,
    root: &Path,
) -> lh_core::testing::extensions::LoadedExtensions {
    let extension_dir = home.join(".local/share/lh/extensions/acme");
    std::fs::create_dir_all(&extension_dir).unwrap();
    std::fs::write(
        extension_dir.join("extension.toml"),
        "name = \"acme\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = []\nkinds = [\"catalog-reader\"]\n",
    )
    .unwrap();
    std::fs::write(
        extension_dir.join("main.lua"),
        r#"register_catalog_reader("acme-reader", function(body)
    return { { id = "m1", display_name = "Model One", thinking_style = "effort", thinking_levels = { "low", "high" } } }
end)"#,
    )
    .unwrap();
    let project = open_project_database(root);
    let loaded = load_extensions(
        root,
        home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    loaded
}

#[tokio::test]
async fn an_extension_reader_parses_a_body_without_a_request() {
    let home = temp_home();
    let root = temp_home();
    let loaded = load_acme_reader_extension(&home, &root).await;
    let user = open_user_database(&home);
    let fetcher = build_catalog_fetcher(&user, &loaded);
    // The reader never performs the request; core fetches from the live stub
    // and hands the reader the body.
    let server = StubServer::start(|_| StubResponse::json("{\"anything\":true}"));
    let decl = declaration(format!("{}/models", server.base_url()), "acme-reader");
    let entries = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "m1");
    assert_eq!(entries[0].thinking_levels, vec!["low", "high"]);
    assert_eq!(
        entries[0].thinking_style,
        Some(lh_core::testing::provider::ThinkingStyle::Effort)
    );
}

#[tokio::test]
async fn an_extension_readers_catalog_serves_offline() {
    let home = temp_home();
    let root = temp_home();
    let loaded = load_acme_reader_extension(&home, &root).await;
    let user = open_user_database(&home);
    let fetcher = build_catalog_fetcher(&user, &loaded);
    let server = StubServer::start(|_| StubResponse::json("{\"anything\":true}"));
    let decl = declaration(format!("{}/models", server.base_url()), "acme-reader");
    let fetched = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    assert_eq!(fetched.len(), 1);

    drop(server);
    let offline = fetcher
        .fetch(&decl, Vec::new(), TimestampMs(2))
        .await
        .unwrap();
    assert_eq!(offline.len(), 1);
    assert_eq!(offline[0].id, "m1");
    assert_eq!(offline[0].thinking_levels, vec!["low", "high"]);
    assert_eq!(
        offline[0].thinking_style,
        Some(lh_core::testing::provider::ThinkingStyle::Effort)
    );
}
