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
