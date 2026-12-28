use rust_i18n::t;

use super::format::{first_line_trimmed, str_field, written_paths};
use crate::transcript::strings::{ASK_QUESTIONS, PLAN_ITEMS};

pub(super) struct ToolArguments {
    pub(super) brief_single_line: String,
    pub(super) full_text: String,
    pub(super) brief_is_cut: bool,
}

impl ToolArguments {
    fn first_line_of(full_text: &str) -> Self {
        let full_text = full_text.trim().to_owned();
        let brief_single_line = first_line_trimmed(&full_text);
        Self {
            brief_is_cut: brief_single_line != full_text,
            brief_single_line,
            full_text,
        }
    }

    fn summarized(brief_single_line: String, full_text: String) -> Self {
        Self {
            brief_single_line,
            full_text,
            brief_is_cut: false,
        }
    }
}

pub(super) fn extract_tool_arguments(tool_name: &str, operation: &str) -> ToolArguments {
    let Some(object) = serde_json::from_str::<serde_json::Value>(operation)
        .ok()
        .and_then(|value| value.as_object().cloned())
    else {
        return ToolArguments::first_line_of(operation);
    };
    let object = &object;
    match tool_name {
        "bash" => ToolArguments::first_line_of(&bash_operation(object)),
        "read" => ToolArguments::first_line_of(&read_target(object)),
        "edit" | "write" => ToolArguments::first_line_of(&written_paths(object)),
        "web_search" => ToolArguments::first_line_of(&format!(
            "\"{}\"",
            str_field(object, &["query", "q"]).unwrap_or("?")
        )),
        "web_fetch" | "web_read" => {
            ToolArguments::first_line_of(str_field(object, &["url"]).unwrap_or("?"))
        }
        "memory" => ToolArguments::first_line_of(&memory_operation(object)),
        "plan" => ToolArguments::first_line_of(
            &object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|entries| t!(PLAN_ITEMS, count = entries.len()).to_string()),
        ),
        "ask" => ask_arguments(object),
        "subagent" => subagent_arguments(object),
        _ => generic_arguments(object),
    }
}

fn memory_operation(object: &serde_json::Map<String, serde_json::Value>) -> String {
    let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
    let path = str_field(object, &["path", "name", "title"]);
    [Some(action), path]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_target(object: &serde_json::Map<String, serde_json::Value>) -> String {
    let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
    let offset = object.get("offset").and_then(serde_json::Value::as_u64);
    let limit = object.get("limit").and_then(serde_json::Value::as_u64);
    let start = offset.unwrap_or(1);
    match (offset, limit) {
        (_, Some(count)) => format!("{path}:{start}-{}", (start + count).saturating_sub(1)),
        (Some(_), None) => format!("{path}:{start}+"),
        (None, None) => path.to_owned(),
    }
}

fn bash_operation(object: &serde_json::Map<String, serde_json::Value>) -> String {
    match (
        str_field(object, &["command"]),
        str_field(object, &["action"]),
    ) {
        (Some(command), _) => command.to_owned(),
        (None, Some("query")) => {
            format!("query {}", str_field(object, &["task_id"]).unwrap_or("?"))
        }
        (None, _) => String::new(),
    }
}

fn ask_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    let questions = object
        .get("questions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let question = item.as_object()?;
            str_field(question, &["question"])
        })
        .collect::<Vec<_>>();
    if questions.len() < 2 {
        let question = questions.first().copied();
        let question = question.or_else(|| str_field(object, &["question"]));
        return ToolArguments::first_line_of(question.unwrap_or_default());
    }
    ToolArguments::summarized(
        t!(ASK_QUESTIONS, count = questions.len()).to_string(),
        questions
            .iter()
            .enumerate()
            .map(|(index, question)| format!("{}. {question}", index + 1))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn subagent_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    let target = match str_field(object, &["action"]) {
        None | Some("spawn") => str_field(object, &["agent"]).unwrap_or("?").to_owned(),
        Some(action) => [Some(action), str_field(object, &["agent"])]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" "),
    };
    let detail = str_field(object, &["description", "task"]).unwrap_or_default();
    let brief_single_line = if detail.is_empty() {
        target
    } else {
        format!("{target}: {}", first_line_trimmed(detail))
    };
    let further = ["task", "child_id", "model"].map(|key| str_field(object, &[key]));
    let full_text = std::iter::once(brief_single_line.as_str())
        .chain(further.into_iter().flatten().filter(|text| *text != detail))
        .collect::<Vec<_>>()
        .join("\n");
    ToolArguments::summarized(brief_single_line, full_text)
}

fn generic_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    let values = object
        .iter()
        .map(|(key, value)| {
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (key, text)
        })
        .collect::<Vec<_>>();
    let brief_is_cut = values.iter().any(|(_, text)| text.contains('\n'));
    let brief_single_line = values
        .iter()
        .map(|(key, text)| format!("{key}={}", first_line_trimmed(text)))
        .collect::<Vec<_>>()
        .join(" ");
    let separator = if brief_is_cut || values.len() > 2 {
        "\n"
    } else {
        " "
    };
    let full_text = values
        .iter()
        .map(|(key, text)| format!("{key}={text}"))
        .collect::<Vec<_>>()
        .join(separator);
    ToolArguments {
        brief_single_line,
        full_text,
        brief_is_cut,
    }
}
