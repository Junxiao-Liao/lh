use super::format::{first_line_trimmed, str_field};
use crate::transcript::strings::{ASK_QUESTIONS, PLAN_ITEMS};

pub(super) struct ToolArguments {
    pub(super) brief_single_line: String,
    pub(super) full_text: String,
    pub(super) always_expandable: bool,
}

pub(super) fn extract_tool_arguments(tool_name: &str, operation: &str) -> ToolArguments {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(operation) else {
        return raw_tool_arguments(operation);
    };
    let Some(object) = value.as_object() else {
        return raw_tool_arguments(operation);
    };
    match tool_name {
        "bash" => extract_bash_arguments(object),
        "read" => {
            let text = format_read_target(object);
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: false,
            }
        }
        "edit" | "write" => {
            single_line_argument(str_field(object, &["path", "file_path"]).unwrap_or("?"))
        }
        "web_search" => {
            let query = str_field(object, &["query", "q"]).unwrap_or("?");
            let text = format!("\"{query}\"");
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: query.contains('\n'),
            }
        }
        "web_fetch" => single_line_argument(str_field(object, &["url"]).unwrap_or("?")),
        "memory" => {
            let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
            let path = str_field(object, &["path", "name", "title"]).unwrap_or("");
            let text = if path.is_empty() {
                action.to_owned()
            } else {
                format!("{action} {path}")
            };
            single_line_argument(&text)
        }
        "plan" => {
            let text = object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|entries| {
                    rust_i18n::t!(PLAN_ITEMS, count = entries.len().to_string()).to_string()
                });
            ToolArguments {
                brief_single_line: text.clone(),
                full_text: text,
                always_expandable: false,
            }
        }
        "ask" => extract_ask_arguments(object),
        "subtask" => extract_subtask_arguments(object),
        _ => extract_generic_arguments(object),
    }
}

fn raw_tool_arguments(operation: &str) -> ToolArguments {
    let trimmed = operation.trim();
    ToolArguments {
        brief_single_line: first_line_trimmed(trimmed),
        full_text: trimmed.to_owned(),
        always_expandable: trimmed.contains('\n'),
    }
}

fn single_line_argument(text: &str) -> ToolArguments {
    ToolArguments {
        brief_single_line: first_line_trimmed(text),
        full_text: text.to_owned(),
        always_expandable: false,
    }
}

fn format_read_target(object: &serde_json::Map<String, serde_json::Value>) -> String {
    let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
    let offset = object.get("offset").and_then(serde_json::Value::as_u64);
    let limit = object.get("limit").and_then(serde_json::Value::as_u64);
    match (offset, limit) {
        (Some(start), Some(count)) => format!("{path}:{start}-{}", start + count),
        (Some(start), None) => format!("{path}:{start}+"),
        _ => path.to_owned(),
    }
}

fn extract_bash_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    if let Some(cmd) = object.get("command").and_then(serde_json::Value::as_str) {
        ToolArguments {
            brief_single_line: first_line_trimmed(cmd),
            full_text: cmd.to_owned(),
            always_expandable: cmd.lines().count() > 1,
        }
    } else if str_field(object, &["action"]) == Some("query") {
        let text = format!("query {}", str_field(object, &["task_id"]).unwrap_or("?"));
        ToolArguments {
            brief_single_line: text.clone(),
            full_text: text,
            always_expandable: false,
        }
    } else {
        ToolArguments {
            brief_single_line: String::new(),
            full_text: String::new(),
            always_expandable: false,
        }
    }
}

fn extract_ask_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    if let Some(items) = object
        .get("questions")
        .and_then(serde_json::Value::as_array)
    {
        let questions: Vec<&str> = items
            .iter()
            .filter_map(|item| {
                item.as_object()
                    .and_then(|obj| str_field(obj, &["question"]))
            })
            .collect();
        if items.len() > 1 {
            let full_text = questions
                .iter()
                .enumerate()
                .map(|(index, question)| format!("{}. {question}", index + 1))
                .collect::<Vec<_>>()
                .join("\n");
            ToolArguments {
                brief_single_line: rust_i18n::t!(ASK_QUESTIONS, count = items.len().to_string())
                    .to_string(),
                full_text,
                always_expandable: !questions.is_empty(),
            }
        } else {
            raw_tool_arguments(questions.first().copied().unwrap_or(""))
        }
    } else {
        raw_tool_arguments(str_field(object, &["question"]).unwrap_or(""))
    }
}

fn extract_subtask_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    let agent = str_field(object, &["agent"]).unwrap_or("agent");
    let label = str_field(object, &["label"]);
    let task = str_field(object, &["task"]);
    let brief_detail = label.or(task).unwrap_or("");
    let brief_single_line = if brief_detail.is_empty() {
        agent.to_owned()
    } else {
        format!("{agent}: {}", first_line_trimmed(brief_detail))
    };
    let full_text = match (label, task) {
        (Some(label), Some(task)) if label != task => format!("{agent}: {label}\n{task}"),
        (_, Some(task)) => format!("{agent}: {task}"),
        (Some(label), None) => format!("{agent}: {label}"),
        (None, None) => agent.to_owned(),
    };
    let always_expandable = full_text.contains('\n') || full_text != brief_single_line;
    ToolArguments {
        brief_single_line,
        full_text,
        always_expandable,
    }
}

fn extract_generic_arguments(object: &serde_json::Map<String, serde_json::Value>) -> ToolArguments {
    let mut brief_pairs = Vec::new();
    let mut full_pairs = Vec::new();
    let mut any_multiline = false;
    for (key, val) in object {
        let raw = match val {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        if raw.contains('\n') {
            any_multiline = true;
        }
        brief_pairs.push(format!("{key}={}", first_line_trimmed(&raw)));
        full_pairs.push(format!("{key}={raw}"));
    }
    let brief_single_line = brief_pairs.join(" ");
    let full_text = if any_multiline || full_pairs.len() > 2 {
        full_pairs.join("\n")
    } else {
        full_pairs.join(" ")
    };
    let always_expandable = any_multiline || full_text != brief_single_line;
    ToolArguments {
        brief_single_line,
        full_text,
        always_expandable,
    }
}
