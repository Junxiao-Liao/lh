//! Declaration resolution: a user declaration replaces the bundled OpenRouter
//! by id, an unknown format fails by name without disabling others, and a model
//! reference resolves to its declaration and model id.

use lh_core::testing::provider::{AuthEntry, ModelReference, ProviderDeclaration, ProviderSet};

fn declaration(id: &str, format: &str) -> ProviderDeclaration {
    ProviderDeclaration {
        id: id.to_owned(),
        base_url: "https://api.example/v1".to_owned(),
        format: format.to_owned(),
        catalog_url: Some("https://api.example/v1/models".to_owned()),
        catalog_reader: Some("openai-list".to_owned()),
        models: Vec::new(),
        auth: AuthEntry::api_key(),
        extra_headers: Vec::new(),
    }
}

#[test]
fn the_bundled_openrouter_declaration_is_present() {
    let (set, errors) = ProviderSet::new(vec![]);
    assert!(errors.is_empty());
    let openrouter = set.get("openrouter").unwrap();
    assert_eq!(openrouter.format, "chat-completions");
    assert_eq!(openrouter.auth, AuthEntry::api_key());
}

#[test]
fn a_user_declaration_replaces_the_bundled_by_id() {
    let (set, errors) = ProviderSet::new(vec![declaration("openrouter", "responses")]);
    assert!(errors.is_empty());
    assert_eq!(set.get("openrouter").unwrap().format, "responses");
}

#[test]
fn an_unknown_format_fails_by_name_without_disabling_others() {
    let (set, errors) = ProviderSet::new(vec![
        declaration("broken", "telepathy"),
        declaration("good", "messages"),
    ]);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].to_string().contains("broken"));
    assert!(errors[0].to_string().contains("telepathy"));
    assert!(set.get("broken").is_none());
    assert!(set.get("good").is_some());
}

#[test]
fn a_model_reference_resolves_to_declaration_and_model() {
    let (set, _) = ProviderSet::new(vec![declaration("acme", "chat-completions")]);
    let reference = ModelReference::parse("acme/models/big").unwrap();
    let (declaration, model) = set.resolve_model(&reference).unwrap();
    assert_eq!(declaration.id, "acme");
    assert_eq!(model, "models/big");
}

#[test]
fn an_undeclared_provider_fails_resolution_by_name() {
    let (set, _) = ProviderSet::new(vec![]);
    let reference = ModelReference::parse("ghost/model").unwrap();
    let error = set.resolve_model(&reference).unwrap_err();
    assert!(error.to_string().contains("ghost"));
}

#[test]
fn the_decisions_format_is_a_valid_declaration() {
    let (set, errors) = ProviderSet::new(vec![declaration("openai-decisions", "decisions")]);
    assert!(errors.is_empty());
    assert!(set.get("openai-decisions").is_some());
}
