use super::DatabaseError;

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

pub(crate) fn ensure_payload(payload: &str) -> Result<(), DatabaseError> {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(_) => Ok(()),
        Err(_) => Err(DatabaseError::InvalidPayload),
    }
}
