use super::super::{DatabaseError, validation::valid_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionId(String);

impl SessionId {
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
