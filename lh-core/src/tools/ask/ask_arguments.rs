use std::collections::HashSet;

use rust_i18n::t;

use super::super::strings::{
    ASK_ALLOW_FREEFORM_BOOL, ASK_ALLOW_MULTIPLE_BOOL, ASK_ARGUMENTS_OBJECT, ASK_DUPLICATE_OPTION,
    ASK_DUPLICATE_QUESTION, ASK_EMPTY_SELECTION, ASK_HEADER_STRING, ASK_MULTIPLE_REQUIRES_OPTIONS,
    ASK_OPTIONS_ARRAY, ASK_OPTION_ITEM, ASK_QUESTIONS_ARRAY, ASK_QUESTIONS_CONFLICT,
    ASK_QUESTION_STRING, ASK_UNKNOWN_KEY,
};
use super::asker::{QuestionItem, QuestionOption};

const MAX_QUESTIONS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskArguments {
    pub questions: Vec<QuestionItem>,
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
    if let Some(raw_questions) = object.get("questions") {
        for key in object.keys() {
            if key != "questions" {
                if matches!(
                    key.as_str(),
                    "question" | "header" | "options" | "allow_freeform" | "allow_multiple"
                ) {
                    return Err(AskArgumentError {
                        message: t!(ASK_QUESTIONS_CONFLICT).to_string(),
                    });
                }
                return Err(AskArgumentError {
                    message: t!(ASK_UNKNOWN_KEY, key = key).to_string(),
                });
            }
        }
        let Some(items) = raw_questions.as_array() else {
            return Err(AskArgumentError {
                message: t!(ASK_QUESTIONS_ARRAY).to_string(),
            });
        };
        if items.is_empty() || items.len() > MAX_QUESTIONS {
            return Err(AskArgumentError {
                message: t!(ASK_QUESTIONS_ARRAY).to_string(),
            });
        }
        let mut questions = Vec::with_capacity(items.len());
        let mut seen_questions = HashSet::new();
        for item in items {
            let Some(item_object) = item.as_object() else {
                return Err(AskArgumentError {
                    message: t!(ASK_QUESTIONS_ARRAY).to_string(),
                });
            };
            let parsed = parse_question_object(item_object)?;
            if !seen_questions.insert(parsed.question.clone()) {
                return Err(AskArgumentError {
                    message: t!(ASK_DUPLICATE_QUESTION).to_string(),
                });
            }
            questions.push(parsed);
        }
        return Ok(AskArguments { questions });
    }
    let single = parse_question_object(object)?;
    Ok(AskArguments {
        questions: vec![single],
    })
}

fn parse_question_object(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<QuestionItem, AskArgumentError> {
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "question" | "header" | "options" | "allow_freeform" | "allow_multiple"
        ) {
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
    let header = match object.get("header") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| AskArgumentError {
                    message: t!(ASK_HEADER_STRING).to_string(),
                })?,
        ),
    };
    let mut options = Vec::new();
    let mut seen_labels = HashSet::new();
    if let Some(raw_options) = object.get("options") {
        let Some(items) = raw_options.as_array() else {
            return Err(AskArgumentError {
                message: t!(ASK_OPTIONS_ARRAY).to_string(),
            });
        };
        for item in items {
            let parsed = parse_option(item)?;
            if !seen_labels.insert(parsed.label.clone()) {
                return Err(AskArgumentError {
                    message: t!(ASK_DUPLICATE_OPTION).to_string(),
                });
            }
            options.push(parsed);
        }
    }
    let allow_freeform = match object.get("allow_freeform") {
        None => true,
        Some(value) => value.as_bool().ok_or_else(|| AskArgumentError {
            message: t!(ASK_ALLOW_FREEFORM_BOOL).to_string(),
        })?,
    };
    let allow_multiple = match object.get("allow_multiple") {
        None => false,
        Some(value) => value.as_bool().ok_or_else(|| AskArgumentError {
            message: t!(ASK_ALLOW_MULTIPLE_BOOL).to_string(),
        })?,
    };
    if allow_multiple && options.is_empty() {
        return Err(AskArgumentError {
            message: t!(ASK_MULTIPLE_REQUIRES_OPTIONS).to_string(),
        });
    }
    if !allow_freeform && options.is_empty() {
        return Err(AskArgumentError {
            message: t!(ASK_EMPTY_SELECTION).to_string(),
        });
    }
    Ok(QuestionItem {
        question,
        header,
        options,
        allow_freeform,
        allow_multiple,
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
