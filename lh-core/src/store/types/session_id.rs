use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

use super::super::{DatabaseError, TimestampMs, validation::valid_id};

const DISTINGUISHING_CHARACTERS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    pub fn new(value: impl Into<String>) -> Result<Self, DatabaseError> {
        let value = value.into();
        if !valid_id(&value) {
            return Err(DatabaseError::InvalidId(value));
        }
        Ok(Self(value))
    }

    pub fn new_at(now: TimestampMs) -> Self {
        let random = uuid::Uuid::new_v4().simple().to_string();
        let distinguishing = random.get(..DISTINGUISHING_CHARACTERS).unwrap_or(&random);
        Self::trusted(format!("s-{}-{distinguishing}", now.0))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn trusted(value: String) -> Self {
        debug_assert!(valid_id(&value));
        Self(value)
    }
}

impl Serialize for SessionId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SessionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}
