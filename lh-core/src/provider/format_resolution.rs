use crate::provider::ProviderDeclaration;

pub fn effective_format_name<'a>(
    declaration: &'a ProviderDeclaration,
    wire_model: &str,
    entry_format: Option<&'a str>,
) -> &'a str {
    if let Some(format) = entry_format {
        return format;
    }
    declaration
        .format_rules
        .iter()
        .find(|rule| pattern_matches(&rule.pattern, wire_model))
        .map(|rule| rule.format.as_str())
        .unwrap_or(declaration.format.as_str())
}

fn pattern_matches(pattern: &str, value: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return value.starts_with(prefix);
    }
    pattern == value
}
