use rust_i18n::t;

use super::super::strings::{
    ASK_ALLOW_FREEFORM_BOOL, ASK_ARGUMENTS_OBJECT, ASK_EMPTY_SELECTION, ASK_OPTIONS_ARRAY,
    ASK_OPTION_ITEM, ASK_QUESTION_STRING, ASK_UNKNOWN_KEY,
};
use super::asker::QuestionOption;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskArguments {
    pub question: String,
    pub options: Vec<QuestionOption>,
    pub allow_freeform: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskArgumentError {
    message: String,
}

impl AskArgumentError {
    pub fn message(&self) -> String {
        self.message.clone()
    }
}

pub fn parse_arguments(raw: &str) -> Result<AskArguments, AskArgumentError> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| AskArgumentError {
            message: t!(ASK_ARGUMENTS_OBJECT).to_string(),
        })?;
    let Some(object) = value.as_object() else {
        return Err(AskArgumentError {
            message: t!(ASK_ARGUMENTS_OBJECT).to_string(),
        });
    };
    for key in object.keys() {
        if !matches!(key.as_str(), "question" | "options" | "allow_freeform") {
            return Err(AskArgumentError {
                message: t!(ASK_UNKNOWN_KEY, key = key).to_string(),
            });
        }
    }
    let question = object
        .get("question")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AskArgumentError {
            message: t!(ASK_QUESTION_STRING).to_string(),
        })?;
    let mut options = Vec::new();
    if let Some(raw_options) = object.get("options") {
        let Some(items) = raw_options.as_array() else {
            return Err(AskArgumentError {
                message: t!(ASK_OPTIONS_ARRAY).to_string(),
            });
        };
        for item in items {
            options.push(parse_option(item)?);
        }
    }
    let allow_freeform = match object.get("allow_freeform") {
        None => options.is_empty(),
        Some(value) => value.as_bool().ok_or_else(|| AskArgumentError {
            message: t!(ASK_ALLOW_FREEFORM_BOOL).to_string(),
        })?,
    };
    if !allow_freeform && options.is_empty() {
        return Err(AskArgumentError {
            message: t!(ASK_EMPTY_SELECTION).to_string(),
        });
    }
    Ok(AskArguments {
        question,
        options,
        allow_freeform,
    })
}

fn parse_option(value: &serde_json::Value) -> Result<QuestionOption, AskArgumentError> {
    if let Some(label) = value.as_str() {
        let label = label.trim();
        if label.is_empty() {
            return Err(AskArgumentError {
                message: t!(ASK_OPTION_ITEM).to_string(),
            });
        }
        return Ok(QuestionOption {
            label: label.to_owned(),
            description: None,
        });
    }
    let Some(object) = value.as_object() else {
        return Err(AskArgumentError {
            message: t!(ASK_OPTION_ITEM).to_string(),
        });
    };
    for key in object.keys() {
        if !matches!(key.as_str(), "label" | "description") {
            return Err(AskArgumentError {
                message: t!(ASK_OPTION_ITEM).to_string(),
            });
        }
    }
    let label = object
        .get("label")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AskArgumentError {
            message: t!(ASK_OPTION_ITEM).to_string(),
        })?;
    let description = match object.get("description") {
        None => None,
        Some(v) => Some(
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| AskArgumentError {
                    message: t!(ASK_OPTION_ITEM).to_string(),
                })?,
        ),
    };
    Ok(QuestionOption { label, description })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn parses_freeform_question_by_default() {
        let parsed = parse_arguments(r#"{"question":"Which port?"}"#).unwrap();
        assert_eq!(parsed.question, "Which port?");
        assert!(parsed.options.is_empty());
        assert!(parsed.allow_freeform);
    }

    #[test]
    fn parses_selection_options_and_defaults_freeform_false() {
        let parsed = parse_arguments(
            r#"{"question":"Pick one","options":["alpha",{"label":"beta","description":"second"}]}"#,
        )
        .unwrap();
        assert!(!parsed.allow_freeform);
        assert_eq!(parsed.options.len(), 2);
        assert_eq!(parsed.options[0].label, "alpha");
        assert_eq!(parsed.options[1].description.as_deref(), Some("second"));
    }

    #[test]
    fn rejects_empty_selection_when_freeform_disabled() {
        assert!(parse_arguments(r#"{"question":"Pick one","allow_freeform":false}"#).is_err());
    }
}
