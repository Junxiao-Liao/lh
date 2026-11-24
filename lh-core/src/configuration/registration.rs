/// A configuration key defined by the feature that owns its values. The key
/// struct lives beside the value type it parses; the engine stores validated
/// text and never names a feature's types.
pub trait ConfigurationKey: Copy {
    const NAME: &'static str;
    type Value;
    fn parse(text: &str) -> Option<Self::Value>;
    fn default_text() -> Option<&'static str>;
    fn invalid_message(value: &str) -> String;
}

/// The registered shape of a key: everything the engine needs to refuse
/// unknown keys, validate input and resolve precedence, with the value types
/// erased. The composition root assembles the key set from the features.
pub struct KeyEntry {
    pub(crate) name: &'static str,
    pub(crate) validates: fn(&str) -> bool,
    pub(crate) default_text: Option<&'static str>,
    pub(crate) invalid_message: fn(&str) -> String,
}

impl KeyEntry {
    pub fn of<K: ConfigurationKey>() -> Self {
        Self {
            name: K::NAME,
            validates: |text| K::parse(text).is_some(),
            default_text: K::default_text(),
            invalid_message: K::invalid_message,
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }
}

/// A dynamic key family: every key shaped `<prefix><name>.<field>` with a
/// registered field validates and resolves like a static key, per full key
/// name. The name segment is non-empty and contains no dot.
pub struct KeyFamily {
    pub(crate) prefix: &'static str,
    pub(crate) fields: &'static [FamilyField],
    pub(crate) reserved_names: &'static [&'static str],
}

pub struct FamilyField {
    pub(crate) suffix: &'static str,
    pub(crate) validates: fn(&str) -> bool,
    pub(crate) invalid_message: fn(&str) -> String,
}

impl KeyFamily {
    pub const fn new(prefix: &'static str, fields: &'static [FamilyField]) -> Self {
        Self {
            prefix,
            fields,
            reserved_names: &[],
        }
    }

    pub const fn with_reserved(
        prefix: &'static str,
        fields: &'static [FamilyField],
        reserved_names: &'static [&'static str],
    ) -> Self {
        Self {
            prefix,
            fields,
            reserved_names,
        }
    }

    pub fn prefix(&self) -> &'static str {
        self.prefix
    }

    /// Splits a full key into its name segment and registered field, or None
    /// when the key does not belong to this family or is malformed.
    pub(crate) fn match_key<'a>(&self, key: &'a str) -> Option<(&'a str, &'static FamilyField)> {
        let rest = key.strip_prefix(self.prefix)?;
        let (name, suffix) = rest.split_once('.')?;
        if name.is_empty()
            || name.contains('.')
            || name.chars().any(char::is_whitespace)
            || self.reserved_names.contains(&name)
        {
            return None;
        }
        let field = self.fields.iter().find(|field| field.suffix == suffix)?;
        Some((name, field))
    }
}
