//! Structured-output validation: a child with an output schema must return a
//! JSON object the schema accepts; prose or an invalid object fails closed.

use serde_json::Value as Json;

pub fn parse_object(report: &str) -> Result<Json, String> {
    let value: Json = serde_json::from_str(report.trim())
        .map_err(|error| format!("the report is not JSON: {error}"))?;
    if !value.is_object() {
        return Err("the report must be a JSON object".to_owned());
    }
    Ok(value)
}

pub fn validate(schema: &Json, value: &Json) -> Result<(), String> {
    let validator = jsonschema::validator_for(schema)
        .map_err(|error| format!("invalid output schema: {error}"))?;
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|error| error.to_string())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use serde_json::json;

    #[test]
    fn an_object_matching_the_schema_validates() {
        let schema = json!({"type":"object","properties":{"count":{"type":"integer"}},"required":["count"]});
        assert!(validate(&schema, &json!({"count": 3})).is_ok());
        assert!(validate(&schema, &json!({"count": "three"})).is_err());
        assert!(validate(&schema, &json!({})).is_err());
    }

    #[test]
    fn prose_and_arrays_are_not_objects() {
        assert!(parse_object("here is the answer").is_err());
        assert!(parse_object("[1, 2]").is_err());
        assert_eq!(parse_object(" {\"a\": 1} ").unwrap(), json!({"a": 1}));
    }
}