use std::borrow::Cow;

pub trait ConfigurationKey: Copy {
    const NAME: &'static str;
    type Value;
    fn parse(text: &str) -> Option<Self::Value>;
    fn default_text() -> Option<&'static str>;
    fn invalid_message(value: &str) -> String;
}

#[derive(Clone)]
pub struct KeyEntry {
    pub(crate) name: Cow<'static, str>,
    pub(crate) validates: fn(&str) -> bool,
    pub(crate) default_text: Option<Cow<'static, str>>,
    pub(crate) invalid_message: fn(&str) -> String,
}

impl KeyEntry {
    pub fn of<K: ConfigurationKey>() -> Self {
        Self {
            name: Cow::Borrowed(K::NAME),
            validates: |text| K::parse(text).is_some(),
            default_text: K::default_text().map(Cow::Borrowed),
            invalid_message: K::invalid_message,
        }
    }

    pub fn dynamic(
        name: String,
        default_text: Option<String>,
        validates: fn(&str) -> bool,
        invalid_message: fn(&str) -> String,
    ) -> Self {
        Self {
            name: Cow::Owned(name),
            validates,
            default_text: default_text.map(Cow::Owned),
            invalid_message,
        }
    }

    pub fn name(&self) -> &str {
        self.name.as_ref()
    }
}

pub(crate) type Validation = fn(&str) -> bool;
pub(crate) type InvalidMessage = fn(&str) -> String;

pub(crate) fn opaque_extension_entry(key: &str) -> Option<(Validation, InvalidMessage)> {
    if key.starts_with("ext.") {
        Some((|_| true, |_| String::new()))
    } else {
        None
    }
}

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
