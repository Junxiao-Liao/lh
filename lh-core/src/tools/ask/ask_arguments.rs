use std::collections::HashSet;

use rust_i18n::t;

use super::super::array_argument::{TextInsteadOfArray, array_argument};
use super::super::strings::{
    ASK_ALLOW_FREEFORM_BOOL, ASK_ALLOW_MULTIPLE_BOOL, ASK_ARGUMENTS_OBJECT, ASK_DUPLICATE_OPTION,
    ASK_DUPLICATE_QUESTION, ASK_EMPTY_SELECTION, ASK_HEADER_STRING, ASK_MULTIPLE_REQUIRES_OPTIONS,
    ASK_OPTION_ITEM, ASK_OPTIONS_ARRAY, ASK_QUESTION_STRING, ASK_QUESTIONS_ARRAY, ASK_UNKNOWN_KEY,
};
use super::asker::{QuestionItem, QuestionOption};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AskArguments {
    pub questions: Vec<QuestionItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AskArgumentError {
    message: String,
}

impl AskArgumentError {
    pub(super) fn message(&self) -> String {
        self.message.clone()
    }
}

impl From<TextInsteadOfArray> for AskArgumentError {
    fn from(problem: TextInsteadOfArray) -> Self {
        Self {
            message: problem.message(),
        }
    }
}

pub(super) fn parse_arguments(raw: &str) -> Result<AskArguments, AskArgumentError> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| AskArgumentError {
        message: t!(ASK_ARGUMENTS_OBJECT).to_string(),
    })?;
    let Some(object) = value.as_object() else {
        return Err(AskArgumentError {
            message: t!(ASK_ARGUMENTS_OBJECT).to_string(),
        });
    };
    for key in object.keys() {
        if key != "questions" {
            return Err(AskArgumentError {
                message: t!(ASK_UNKNOWN_KEY, key = key).to_string(),
            });
        }
    }
    let items = array_argument(object, "questions")?
        .filter(|items| !items.is_empty())
        .ok_or_else(|| AskArgumentError {
            message: t!(ASK_QUESTIONS_ARRAY).to_string(),
        })?;
    let mut questions = Vec::with_capacity(items.len());
    let mut seen_questions = HashSet::new();
    for item in items.iter() {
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
    Ok(AskArguments { questions })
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
    if object.contains_key("options") {
        let items = array_argument(object, "options")?
            .filter(|items| !items.is_empty())
            .ok_or_else(|| AskArgumentError {
                message: t!(ASK_OPTIONS_ARRAY).to_string(),
            })?;
        for item in items.iter() {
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
