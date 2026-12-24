use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{ConfigKeyDecl, SecretDecl};
use rust_i18n::t;

use super::stdout_styled;
use crate::{
    cli_ui,
    ext::strings::{
        BADGE_NEEDS_CONFIG, BADGE_OFF, BADGE_ON, CONFIG_FIELD_LINE, CONFIG_FIELDS_HEADING,
        CONFIG_HEADING, CONFIG_NO_FIELDS, CONFIG_SECRET_LINE, CONFIG_SECRETS_HEADING,
        CONFIG_WARNING_ISSUES, FIELD_DEFAULT_TAG, FIELD_OPTIONS_TAG, FIELD_RANGE_TAG,
        FIELD_REQUIRED_TAG, FIELD_UNSET, SECRET_STATE_CONFIGURED, SECRET_STATE_MISSING,
    },
};

pub(crate) struct ConfigFieldDisplay<'a> {
    pub decl: &'a ConfigKeyDecl,
    pub value: &'a str,
    pub source: Option<WriteScope>,
}

pub(crate) struct SecretFieldDisplay<'a> {
    pub decl: &'a SecretDecl,
    pub env_var: &'a str,
    pub configured: bool,
}

pub(crate) struct ConfigSummaryDisplay<'a> {
    pub name: &'a str,
    pub enabled: bool,
    pub needs_config: bool,
    pub source_tag: &'a str,
    pub fields: &'a [ConfigFieldDisplay<'a>],
    pub secrets: &'a [SecretFieldDisplay<'a>],
    pub issues: &'a [String],
}

pub(crate) fn format_config_summary(summary: &ConfigSummaryDisplay<'_>) -> String {
    let styled = stdout_styled();
    let status = format_status_badge(summary.enabled, summary.needs_config);
    let mut lines = vec![cli_ui::format_heading(
        t!(
            CONFIG_HEADING,
            name = summary.name,
            status = status.as_str(),
            source = summary.source_tag
        )
        .as_ref(),
        styled,
    )];
    if summary.fields.is_empty() && summary.secrets.is_empty() {
        lines.push(t!(CONFIG_NO_FIELDS).to_string());
    }
    if !summary.fields.is_empty() {
        lines.push(t!(CONFIG_FIELDS_HEADING).to_string());
        lines.extend(summary.fields.iter().map(format_field_line));
    }
    if !summary.secrets.is_empty() {
        lines.push(t!(CONFIG_SECRETS_HEADING).to_string());
        lines.extend(summary.secrets.iter().map(format_secret_line));
    }
    if !summary.issues.is_empty() {
        let joined = summary.issues.join("; ");
        let warn = t!(
            CONFIG_WARNING_ISSUES,
            name = summary.name,
            issues = joined.as_str()
        )
        .to_string();
        lines.push(cli_ui::format_warn(&warn, styled));
    }
    lines.join("\n")
}

fn format_status_badge(enabled: bool, needs_config: bool) -> String {
    match (enabled, needs_config) {
        (false, true) => t!(BADGE_NEEDS_CONFIG).to_string(),
        (true, true) => format!("{} {}", t!(BADGE_ON), t!(BADGE_NEEDS_CONFIG)),
        (true, false) => t!(BADGE_ON).to_string(),
        (false, false) => t!(BADGE_OFF).to_string(),
    }
}

fn format_field_line(field: &ConfigFieldDisplay<'_>) -> String {
    let required = if field.decl.required {
        t!(FIELD_REQUIRED_TAG).to_string()
    } else {
        String::new()
    };
    let display_val = if field.value.trim().is_empty() {
        t!(FIELD_UNSET).to_string()
    } else {
        field.value.to_owned()
    };
    let mut meta_parts = Vec::new();
    if let Some(scope) = field.source {
        meta_parts.push(scope.as_str().to_owned());
    }
    if let Some(default) = &field.decl.default
        && !default.is_empty()
    {
        meta_parts.push(t!(FIELD_DEFAULT_TAG, value = default.as_str()).to_string());
    }
    if !field.decl.options.is_empty() {
        let joined = field.decl.options.join("|");
        meta_parts.push(t!(FIELD_OPTIONS_TAG, options = joined.as_str()).to_string());
    }
    if field.decl.min.is_some() || field.decl.max.is_some() {
        let min_text = field.decl.min.map_or_else(String::new, |v| v.to_string());
        let max_text = field.decl.max.map_or_else(String::new, |v| v.to_string());
        meta_parts.push(
            t!(
                FIELD_RANGE_TAG,
                min = min_text.as_str(),
                max = max_text.as_str()
            )
            .to_string(),
        );
    }
    let meta = if meta_parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", meta_parts.join(", "))
    };
    t!(
        CONFIG_FIELD_LINE,
        name = field.decl.name.as_str(),
        value_type = field.decl.value_type.as_str(),
        required = required.as_str(),
        value = display_val.as_str(),
        meta = meta.as_str()
    )
    .to_string()
}

fn format_secret_line(secret: &SecretFieldDisplay<'_>) -> String {
    let state = if secret.configured {
        t!(SECRET_STATE_CONFIGURED).to_string()
    } else {
        t!(SECRET_STATE_MISSING).to_string()
    };
    let required = if secret.decl.required {
        t!(FIELD_REQUIRED_TAG).to_string()
    } else {
        String::new()
    };
    t!(
        CONFIG_SECRET_LINE,
        name = secret.decl.name.as_str(),
        env = secret.env_var,
        state = state.as_str(),
        required = required.as_str()
    )
    .to_string()
}
