use std::collections::{BTreeMap, HashSet};

use agent_client_protocol::{v1, v2};
use lh_core::api::tools::{QuestionAnswer, QuestionError, QuestionItem, QuestionPrompt};
use rust_i18n::t;

use super::question_form::question_fields;

enum AnswerValue<'a> {
    Text(&'a str),
    Selections(&'a [String]),
    Invalid,
}

pub(super) fn read_v1_answers(
    prompt: &QuestionPrompt,
    content: Option<&BTreeMap<String, v1::schema::ElicitationContentValue>>,
) -> Result<QuestionAnswer, QuestionError> {
    read_answers(prompt, |key| {
        content
            .and_then(|map| map.get(key))
            .map(|value| match value {
                v1::schema::ElicitationContentValue::String(text) => AnswerValue::Text(text),
                v1::schema::ElicitationContentValue::StringArray(items) => {
                    AnswerValue::Selections(items)
                }
                _ => AnswerValue::Invalid,
            })
    })
}

pub(super) fn read_v2_answers(
    prompt: &QuestionPrompt,
    content: Option<&BTreeMap<String, v2::schema::ElicitationContentValue>>,
) -> Result<QuestionAnswer, QuestionError> {
    read_answers(prompt, |key| {
        content
            .and_then(|map| map.get(key))
            .map(|value| match value {
                v2::schema::ElicitationContentValue::String(text) => AnswerValue::Text(text),
                v2::schema::ElicitationContentValue::StringArray(items) => {
                    AnswerValue::Selections(items)
                }
                _ => AnswerValue::Invalid,
            })
    })
}

fn read_answers<'a>(
    prompt: &QuestionPrompt,
    read: impl Fn(&str) -> Option<AnswerValue<'a>>,
) -> Result<QuestionAnswer, QuestionError> {
    let mut any_answered = false;
    let mut replies = Vec::with_capacity(prompt.questions.len());
    for (index, item) in prompt.questions.iter().enumerate() {
        let (answer, other, note) = question_fields(index, prompt.questions.len());
        let answers = question_selections(item, read(&answer).as_ref(), read(&other).as_ref())?;
        let note = optional_text(read(&note).as_ref())?;
        any_answered |= !answers.is_empty();
        replies.push(format_answer(
            &item.question,
            &answers,
            note,
            prompt.questions.len() > 1,
        ));
    }
    if !any_answered {
        return Err(QuestionError::new(
            t!("question.acp_empty_answer").to_string(),
        ));
    }
    Ok(QuestionAnswer::Answered(replies.join("\n\n")))
}

fn optional_text(value: Option<&AnswerValue<'_>>) -> Result<Option<String>, QuestionError> {
    match value {
        None => Ok(None),
        Some(AnswerValue::Text(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Some(_) => Err(invalid_answer()),
    }
}

fn question_selections(
    item: &QuestionItem,
    answer: Option<&AnswerValue<'_>>,
    other: Option<&AnswerValue<'_>>,
) -> Result<Vec<String>, QuestionError> {
    let custom = optional_text(other)?;
    if item.options.is_empty() {
        if custom.is_some() {
            return Err(invalid_answer());
        }
        return match answer {
            None => Ok(Vec::new()),
            Some(AnswerValue::Text(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![trimmed.to_owned()])
                }
            }
            Some(_) => Err(invalid_answer()),
        };
    }

    if !item.allow_freeform && custom.is_some() {
        return Err(invalid_answer());
    }
    let mut selected = Vec::new();
    match answer {
        None => {}
        Some(&AnswerValue::Text(text)) if !item.allow_multiple => {
            if !text.is_empty() {
                if !item.options.iter().any(|option| option.label == text) {
                    return Err(invalid_answer());
                }
                selected.push(text.to_owned());
            }
        }
        Some(&AnswerValue::Selections(items)) if item.allow_multiple => {
            let mut seen = HashSet::new();
            for label in items {
                if label.is_empty()
                    || !item.options.iter().any(|option| option.label == *label)
                    || !seen.insert(label)
                {
                    return Err(invalid_answer());
                }
                selected.push(label.clone());
            }
        }
        Some(_) => return Err(invalid_answer()),
    }
    if custom.is_some() && !item.allow_multiple && !selected.is_empty() {
        return Err(invalid_answer());
    }
    if let Some(custom) = custom {
        selected.push(custom);
    }
    Ok(selected)
}

fn format_answer(question: &str, answers: &[String], note: Option<String>, batch: bool) -> String {
    let base = match answers {
        [] => t!("question.review_unanswered").to_string(),
        [answer] => answer.clone(),
        answers => answers
            .iter()
            .map(|answer| format!("- {answer}"))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let mut block = if batch {
        if answers.len() > 1 {
            t!(
                super::strings::QUESTION_ANSWER_MULTI,
                question = question,
                answer = base
            )
            .to_string()
        } else {
            t!(
                super::strings::QUESTION_ANSWER,
                question = question,
                answer = base
            )
            .to_string()
        }
    } else {
        base
    };
    if let Some(note) = note {
        block.push_str(t!(crate::question::strings::NOTE_SUFFIX, note = note.as_str()).as_ref());
    }
    block
}

fn invalid_answer() -> QuestionError {
    QuestionError::new(t!("question.acp_invalid_answer").to_string())
}
