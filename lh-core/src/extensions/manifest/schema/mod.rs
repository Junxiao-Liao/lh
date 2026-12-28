mod raw;
mod types;

use rust_i18n::t;

use crate::provider::{
    AuthEntry, FormatRule, ModelEntry, ProviderDeclaration, ThinkingStyle, formats,
};

use self::raw::{
    RawAuth, RawConfigKey, RawFormatRule, RawManifest, RawProvider, RawProviderModel, RawSecret,
};
pub use self::types::{
    ConfigKeyDecl, Kind, Manifest, ManifestError, Primitive, SecretDecl, WebServiceDecl,
    WebServiceKeyCheck,
};

pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
    let raw: RawManifest =
        toml::from_str(text).map_err(|error| ManifestError::InvalidToml(error.to_string()))?;
    if raw.name.is_empty() {
        return Err(ManifestError::EmptyField("name"));
    }
    if raw.version.is_empty() {
        return Err(ManifestError::EmptyField("version"));
    }
    if let Some(ref entry) = raw.entry
        && entry.trim().is_empty()
    {
        return Err(ManifestError::EmptyField("entry"));
    }
    let primitives = raw
        .primitives
        .iter()
        .map(|name| {
            Primitive::parse(name).ok_or_else(|| ManifestError::UnknownPrimitive(name.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let kinds = raw
        .kinds
        .iter()
        .map(|name| Kind::parse(name).ok_or_else(|| ManifestError::UnknownKind(name.clone())))
        .collect::<Result<Vec<_>, _>>()?;
    let provider = raw.provider.map(parse_provider).transpose()?;
    let config_keys = raw
        .config
        .iter()
        .map(parse_config_key)
        .collect::<Result<Vec<_>, _>>()?;
    let secrets = raw
        .secrets
        .iter()
        .map(parse_secret)
        .collect::<Result<Vec<_>, _>>()?;
    if raw.entry.is_none() {
        if !kinds.is_empty() {
            return Err(ManifestError::EntryRequired("kinds"));
        }
        if !primitives.is_empty() {
            return Err(ManifestError::EntryRequired("primitives"));
        }
        if !secrets.is_empty() {
            return Err(ManifestError::EntryRequired("secrets"));
        }
    }
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        description: raw.description,
        entry: raw.entry,
        default_enabled: raw.default_enabled,
        primitives,
        kinds,
        provider,
        config_keys,
        secrets,
        web_service: raw.web_service,
    })
}

fn parse_provider(raw: RawProvider) -> Result<ProviderDeclaration, ManifestError> {
    let invalid = |detail: String| ManifestError::InvalidProvider(detail);
    if raw.id.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_ID_EMPTY).to_string(),
        ));
    }
    if raw.base_url.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_BASE_URL_EMPTY).to_string(),
        ));
    }
    if raw.format.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_FORMAT_EMPTY).to_string(),
        ));
    }
    if raw
        .catalog_url
        .as_deref()
        .is_some_and(|url| url.trim().is_empty())
    {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_CATALOG_URL_EMPTY).to_string(),
        ));
    }
    if raw
        .catalog_reader
        .as_deref()
        .is_some_and(|reader| reader.trim().is_empty())
    {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_CATALOG_READER_EMPTY).to_string(),
        ));
    }
    let auth = parse_provider_auth(raw.auth)?;
    let mut extra_headers = Vec::with_capacity(raw.extra_headers.len());
    for (name, value) in raw.extra_headers {
        if name.trim().is_empty() {
            return Err(invalid(
                t!(crate::extensions::strings::VALIDATION_EXTRA_HEADER_NAME_EMPTY).to_string(),
            ));
        }
        extra_headers.push((name, value));
    }
    if formats::resolve(&raw.format).is_none() {
        return Err(invalid(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = raw.format.as_str()
            )
            .to_string(),
        ));
    }
    let parse_models = |models: Vec<RawProviderModel>| {
        models
            .into_iter()
            .map(parse_provider_model)
            .collect::<Result<Vec<_>, _>>()
    };
    let models = parse_models(raw.models)?;
    let model_facts = parse_models(raw.model_facts)?;
    let format_rules = raw
        .format_rules
        .into_iter()
        .map(parse_format_rule)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ProviderDeclaration {
        id: raw.id,
        display_name: raw.display_name,
        base_url: raw.base_url,
        format: raw.format,
        catalog_url: raw.catalog_url,
        catalog_reader: raw.catalog_reader,
        models,
        model_facts,
        format_rules,
        auth,
        extra_headers,
        key_page: raw.key_page,
        key_check_url: raw.key_check_url,
        expects_reasoning_text: raw.expects_reasoning_text,
    })
}

fn parse_provider_auth(raw: Option<RawAuth>) -> Result<AuthEntry, ManifestError> {
    let invalid = ManifestError::InvalidProvider;
    let auth = raw.ok_or_else(|| {
        invalid(t!(crate::extensions::strings::VALIDATION_AUTH_REQUIRED).to_string())
    })?;
    match auth.kind.as_str() {
        "none" => Ok(AuthEntry::None),
        "api-key" => {
            if auth
                .header
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                return Err(invalid(
                    t!(crate::extensions::strings::VALIDATION_AUTH_HEADER_EMPTY).to_string(),
                ));
            }
            if auth
                .env_var
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                return Err(invalid(
                    t!(crate::extensions::strings::VALIDATION_AUTH_ENV_VAR_EMPTY).to_string(),
                ));
            }
            Ok(AuthEntry::ApiKey {
                header: auth.header,
                prefix: auth.prefix,
                env_var: auth.env_var,
            })
        }
        "login" => {
            let flow = auth.flow.filter(|flow| !flow.is_empty()).ok_or_else(|| {
                invalid(t!(crate::extensions::strings::VALIDATION_LOGIN_FLOW_EMPTY).to_string())
            })?;
            Ok(AuthEntry::Login { flow })
        }
        other => Err(invalid(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_AUTH_KIND,
                kind = other
            )
            .to_string(),
        )),
    }
}

fn parse_provider_model(raw: RawProviderModel) -> Result<ModelEntry, ManifestError> {
    if raw.id.trim().is_empty() {
        return Err(ManifestError::InvalidProvider(
            t!(crate::extensions::strings::VALIDATION_MODEL_ID_EMPTY).to_string(),
        ));
    }
    let thinking_style = match raw.thinking_style.as_deref() {
        None => None,
        Some("effort") => Some(ThinkingStyle::Effort),
        Some("budget") => Some(ThinkingStyle::Budget),
        Some(other) => {
            return Err(ManifestError::InvalidProvider(
                t!(
                    crate::extensions::strings::VALIDATION_UNKNOWN_THINKING_STYLE,
                    style = other
                )
                .to_string(),
            ));
        }
    };
    if let Some(format) = raw.format.as_deref()
        && formats::resolve(format).is_none()
    {
        return Err(ManifestError::InvalidProvider(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = format
            )
            .to_string(),
        ));
    }
    Ok(ModelEntry {
        id: raw.id,
        display_name: raw.display_name,
        context_window: raw.context_window,
        output_limit: raw.output_limit,
        thinking_levels: raw.thinking_levels,
        thinking_style,
        input_image: raw.input_image,
        format: raw.format,
    })
}

fn parse_format_rule(raw: RawFormatRule) -> Result<FormatRule, ManifestError> {
    if raw.pattern.trim().is_empty() {
        return Err(ManifestError::InvalidProvider(
            t!(crate::extensions::strings::VALIDATION_FORMAT_PATTERN_EMPTY).to_string(),
        ));
    }
    if formats::resolve(&raw.format).is_none() {
        return Err(ManifestError::InvalidProvider(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = raw.format.as_str()
            )
            .to_string(),
        ));
    }
    Ok(FormatRule {
        pattern: raw.pattern,
        format: raw.format,
    })
}

fn parse_config_key(raw: &RawConfigKey) -> Result<ConfigKeyDecl, ManifestError> {
    let valid_name = !raw.name.is_empty()
        && raw
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !valid_name {
        return Err(ManifestError::InvalidConfigKey(
            t!(crate::extensions::strings::VALIDATION_NAME_CHARSET).to_string(),
        ));
    }
    if !matches!(
        raw.value_type.as_str(),
        "string"
            | "url"
            | "command"
            | "enum"
            | "bool"
            | "boolean"
            | "integer"
            | "int"
            | "float"
            | "number"
    ) {
        return Err(ManifestError::InvalidConfigKey(
            t!(
                crate::extensions::strings::VALIDATION_UNSUPPORTED_CONFIG_TYPE,
                value_type = raw.value_type.as_str()
            )
            .to_string(),
        ));
    }
    if raw.value_type == "enum" {
        if raw.options.is_empty() {
            return Err(ManifestError::InvalidConfigKey(
                t!(
                    crate::extensions::strings::VALIDATION_ENUM_OPTIONS_REQUIRED,
                    name = raw.name.as_str()
                )
                .to_string(),
            ));
        }
        if raw.options.iter().any(|opt| opt.trim().is_empty()) {
            return Err(ManifestError::InvalidConfigKey(
                t!(
                    crate::extensions::strings::VALIDATION_ENUM_OPTION_EMPTY,
                    name = raw.name.as_str()
                )
                .to_string(),
            ));
        }
    }
    if let (Some(min), Some(max)) = (raw.min, raw.max)
        && min > max
    {
        return Err(ManifestError::InvalidConfigKey(
            t!(
                crate::extensions::strings::VALIDATION_INTEGER_RANGE_INVALID,
                name = raw.name.as_str(),
                min = min,
                max = max
            )
            .to_string(),
        ));
    }
    Ok(ConfigKeyDecl {
        name: raw.name.clone(),
        label: raw.label.clone(),
        value_type: raw.value_type.clone(),
        required: raw.required,
        default: raw.default.clone(),
        options: raw.options.clone(),
        min: raw.min,
        max: raw.max,
        placeholder: raw.placeholder.clone(),
        description: raw.description.clone(),
    })
}

fn parse_secret(raw: &RawSecret) -> Result<SecretDecl, ManifestError> {
    let valid_name = !raw.name.is_empty()
        && raw
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if !valid_name {
        return Err(ManifestError::InvalidSecret(
            t!(crate::extensions::strings::VALIDATION_SECRET_NAME_CHARSET).to_string(),
        ));
    }
    if raw
        .env_var
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(ManifestError::InvalidSecret(
            t!(crate::extensions::strings::VALIDATION_SECRET_ENV_VAR_EMPTY).to_string(),
        ));
    }
    if raw.hosts.is_empty() {
        return Err(ManifestError::InvalidSecret(
            t!(
                crate::extensions::strings::VALIDATION_SECRET_HOSTS_REQUIRED,
                name = raw.name.as_str()
            )
            .to_string(),
        ));
    }
    let mut hosts = Vec::with_capacity(raw.hosts.len());
    for host in &raw.hosts {
        let normalized = host.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized.chars().any(char::is_whitespace) {
            return Err(ManifestError::InvalidSecret(
                t!(
                    crate::extensions::strings::VALIDATION_SECRET_INVALID_HOST,
                    name = raw.name.as_str(),
                    host = host.as_str()
                )
                .to_string(),
            ));
        }
        hosts.push(normalized);
    }
    Ok(SecretDecl {
        name: raw.name.clone(),
        label: raw.label.clone(),
        required: raw.required,
        env_var: raw.env_var.clone(),
        hosts,
        description: raw.description.clone(),
    })
}
