use agent_client_protocol::{v1, v2};
use lh_core::api::tools::QuestionPrompt;
use rust_i18n::t;

pub(super) fn form_message(prompt: &QuestionPrompt) -> String {
    match prompt.questions.as_slice() {
        [item] => item.question.clone(),
        _ => t!("question.acp_batch_message").to_string(),
    }
}

pub(super) fn question_fields(index: usize, count: usize) -> (String, String, String) {
    if count == 1 {
        return ("answer".into(), "other".into(), "note".into());
    }
    let key = format!("question_{}", index + 1);
    (key.clone(), format!("{key}_other"), format!("{key}_note"))
}

pub(super) fn build_v1_form(prompt: &QuestionPrompt) -> v1::schema::ElicitationSchema {
    use v1::schema;

    let mut form = schema::ElicitationSchema::new();
    for (index, item) in prompt.questions.iter().enumerate() {
        let (answer, other, note) = question_fields(index, prompt.questions.len());
        let required =
            prompt.questions.len() == 1 && (item.options.is_empty() || !item.allow_freeform);
        if item.options.is_empty() {
            form = form.property(
                answer,
                schema::StringPropertySchema::new()
                    .title(item.question.clone())
                    .min_length(1),
                required,
            );
        } else {
            let options = item
                .options
                .iter()
                .map(|option| {
                    schema::EnumOption::new(option.label.clone(), option.label.clone())
                        .description(option.description.clone())
                })
                .collect();
            form = if item.allow_multiple {
                form.property(
                    answer,
                    schema::MultiSelectPropertySchema::titled(options)
                        .title(item.question.clone())
                        .min_items(1),
                    required,
                )
            } else {
                form.property(
                    answer,
                    schema::StringPropertySchema::new()
                        .title(item.question.clone())
                        .one_of(options),
                    required,
                )
            };
            if item.allow_freeform {
                form = form.property(
                    other,
                    schema::StringPropertySchema::new()
                        .title(
                            t!("question.acp_other", question = item.question.as_str()).to_string(),
                        )
                        .min_length(1),
                    false,
                );
            }
        }
        form = form.property(
            note,
            schema::StringPropertySchema::new()
                .title(t!("question.acp_note", question = item.question.as_str()).to_string()),
            false,
        );
    }
    form
}

pub(super) fn build_v2_form(prompt: &QuestionPrompt) -> v2::schema::ElicitationSchema {
    use v2::schema;

    let mut form = schema::ElicitationSchema::new();
    for (index, item) in prompt.questions.iter().enumerate() {
        let (answer, other, note) = question_fields(index, prompt.questions.len());
        let required =
            prompt.questions.len() == 1 && (item.options.is_empty() || !item.allow_freeform);
        if item.options.is_empty() {
            form = form.property(
                answer,
                schema::StringPropertySchema::new()
                    .title(item.question.clone())
                    .min_length(1),
                required,
            );
        } else {
            let options = item
                .options
                .iter()
                .map(|option| {
                    schema::EnumOption::new(option.label.clone(), option.label.clone())
                        .description(option.description.clone())
                })
                .collect();
            form = if item.allow_multiple {
                form.property(
                    answer,
                    schema::MultiSelectPropertySchema::titled(options)
                        .title(item.question.clone())
                        .min_items(1),
                    required,
                )
            } else {
                form.property(
                    answer,
                    schema::StringPropertySchema::new()
                        .title(item.question.clone())
                        .one_of(options),
                    required,
                )
            };
            if item.allow_freeform {
                form = form.property(
                    other,
                    schema::StringPropertySchema::new()
                        .title(
                            t!("question.acp_other", question = item.question.as_str()).to_string(),
                        )
                        .min_length(1),
                    false,
                );
            }
        }
        form = form.property(
            note,
            schema::StringPropertySchema::new()
                .title(t!("question.acp_note", question = item.question.as_str()).to_string()),
            false,
        );
    }
    form
}
