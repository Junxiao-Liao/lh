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
