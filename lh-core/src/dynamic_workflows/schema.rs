use rust_i18n::t;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use serde_json::Value as Json;

const MAX_CACHED_SCHEMAS: usize = 128;

static SCHEMA_CACHE: OnceLock<Mutex<HashMap<String, Arc<jsonschema::Validator>>>> = OnceLock::new();

pub(super) struct CompiledSchema {
    validator: Arc<jsonschema::Validator>,
}

impl CompiledSchema {
    pub(super) fn compile(schema: &Json) -> Result<Self, String> {
        let cache = SCHEMA_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let cache_key = serde_json::to_string(schema).ok();
        if let Some(key) = cache_key.as_deref() {
            let guard = cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(validator) = guard.get(key) {
                return Ok(Self {
                    validator: Arc::clone(validator),
                });
            }
        }
        let validator = Arc::new(jsonschema::validator_for(schema).map_err(|error| {
            t!(
                super::strings::INVALID_OUTPUT_SCHEMA,
                error = error.to_string()
            )
            .to_string()
        })?);
        if let Some(key) = cache_key {
            let mut guard = cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() >= MAX_CACHED_SCHEMAS {
                guard.clear();
            }
            guard.insert(key, Arc::clone(&validator));
        }
        Ok(Self { validator })
    }

    pub(super) fn validate(&self, value: &Json) -> Result<(), String> {
        let errors: Vec<String> = self
            .validator
            .iter_errors(value)
            .map(|error| error.to_string())
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

pub(super) fn parse_object(report: &str) -> Result<Json, String> {
    let value: Json = serde_json::from_str(report.trim()).map_err(|error| {
        t!(super::strings::REPORT_NOT_JSON, error = error.to_string()).to_string()
    })?;
    if !value.is_object() {
        return Err(t!(super::strings::REPORT_NOT_OBJECT).to_string());
    }
    Ok(value)
}
