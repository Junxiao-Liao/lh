//! The one bundled read-only provider declaration. A user declaration replaces
//! it by id; a project manifest cannot carry a declaration at all.

use super::declaration::{AuthEntry, ProviderDeclaration};

pub fn openrouter() -> ProviderDeclaration {
    ProviderDeclaration {
        id: "openrouter".to_owned(),
        base_url: "https://openrouter.ai/api/v1".to_owned(),
        format: "chat-completions".to_owned(),
        catalog_url: "https://openrouter.ai/api/v1/models".to_owned(),
        catalog_reader: super::catalog::CORE_READER_NAME.to_owned(),
        auth: AuthEntry::ApiKey,
    }
}
