use super::{AuthEntry, Credential, ProviderDeclaration};

pub fn auth_headers(
    declaration: &ProviderDeclaration,
    credential: &Credential,
) -> Vec<(String, String)> {
    auth_headers_for_format(declaration, credential, &declaration.format)
}

pub(super) fn auth_headers_for_format(
    declaration: &ProviderDeclaration,
    credential: &Credential,
    format_name: &str,
) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    match credential {
        Credential::None => {}
        Credential::ApiKey { api_key } => {
            let (custom_header, custom_prefix) = match &declaration.auth {
                AuthEntry::ApiKey { header, prefix, .. } => (header.as_deref(), prefix.as_deref()),
                _ => (None, None),
            };
            let (name, value) = match (custom_header, custom_prefix) {
                (Some(header), Some(prefix)) => {
                    (header.to_owned(), format!("{prefix}{}", api_key.expose()))
                }
                (Some(header), None) => (header.to_owned(), api_key.expose().to_owned()),
                (None, Some(prefix)) => {
                    let default_header = default_auth_header(format_name);
                    (
                        default_header.to_owned(),
                        format!("{prefix}{}", api_key.expose()),
                    )
                }
                (None, None) => match format_name {
                    "messages" => ("x-api-key".to_owned(), api_key.expose().to_owned()),
                    "gemini" => ("x-goog-api-key".to_owned(), api_key.expose().to_owned()),
                    _ => (
                        "authorization".to_owned(),
                        format!("Bearer {}", api_key.expose()),
                    ),
                },
            };
            headers.push((name, value));
        }
        Credential::Login(tokens) => {
            headers.push((
                "authorization".to_owned(),
                format!("Bearer {}", tokens.access_token.expose()),
            ));
        }
    }
    headers.extend(declaration.extra_headers.iter().cloned());
    headers
}

fn default_auth_header(format: &str) -> &'static str {
    match format {
        "messages" => "x-api-key",
        "gemini" => "x-goog-api-key",
        _ => "authorization",
    }
}
