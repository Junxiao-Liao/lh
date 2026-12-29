use std::borrow::Cow;

use rust_i18n::t;
use serde_json::{Map, Value};

use super::strings::TEXT_INSTEAD_OF_ARRAY;

#[derive(Debug)]
pub(super) struct TextInsteadOfArray {
    name: &'static str,
}

impl TextInsteadOfArray {
    pub(super) fn message(&self) -> String {
        t!(TEXT_INSTEAD_OF_ARRAY, name = self.name).into_owned()
    }
}

pub(super) fn array_argument<'a>(
    object: &'a Map<String, Value>,
    name: &'static str,
) -> Result<Option<Cow<'a, [Value]>>, TextInsteadOfArray> {
    match object.get(name) {
        Some(Value::Array(items)) => Ok(Some(Cow::Borrowed(items))),
        Some(Value::String(text)) => serde_json::from_str(text)
            .map(|items| Some(Cow::Owned(items)))
            .map_err(|_| TextInsteadOfArray { name }),
        _ => Ok(None),
    }
}
