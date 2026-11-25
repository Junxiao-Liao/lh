use super::declaration::{AuthEntry, ProviderDeclaration};

pub fn openrouter() -> ProviderDeclaration {
    ProviderDeclaration {
        id: "openrouter".to_owned(),
        base_url: "https://openrouter.ai/api/v1".to_owned(),
        format: "chat-completions".to_owned(),
        catalog_url: Some("https://openrouter.ai/api/v1/models".to_owned()),
        catalog_reader: Some(super::catalog::CORE_READER_NAME.to_owned()),
        models: Vec::new(),
        auth: AuthEntry::api_key(),
        extra_headers: Vec::new(),
    }
}
