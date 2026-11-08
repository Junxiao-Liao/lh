use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use crate::store::{DatabaseError, valid_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFileId(String);

impl OutputFileId {
    pub fn new(value: impl Into<String>) -> Result<Self, DatabaseError> {
        let value = value.into();
        if !valid_id(&value) {
            return Err(DatabaseError::InvalidId(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn trusted(value: String) -> Self {
        debug_assert!(valid_id(&value));
        Self(value)
    }
}

impl Serialize for OutputFileId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for OutputFileId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}
