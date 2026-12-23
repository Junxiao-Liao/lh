use super::format::{first_line_trimmed, str_field};
use crate::transcript::strings::{ASK_QUESTIONS, PLAN_ITEMS};

pub(super) struct ToolArguments {
    pub(super) brief_single_line: String,
    pub(super) full_text: String,
    pub(super) always_expandable: bool,
}

pub(super) fn extract_tool_arguments(tool_name: &str, operation: &str) -> ToolArguments {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(operation) else {
        let trimmed = operation.trim();
        return ToolArguments {
            brief_single_line: first_line_trimmed(trimmed),
            full_text: trimmed.to_owned(),
            always_expandable: trimmed.contains('\n'),
        };
    };
    let Some(object) = value.as_object() else {
        let trimmed = operation.trim();
        return ToolArguments {
            brief_single_line: first_line_trimmed(trimmed),
            full_text: trimmed.to_owned(),
            always_expandable: trimmed.contains('\n'),
        };
    };
    match tool_name {
        "bash" => {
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
        "read" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            let offset = object.get("offset").and_then(serde_json::Value::as_u64);
            let limit = object.get("limit").and_then(serde_json::Value::as_u64);
            let text = match (offset, limit) {
                (Some(start), Some(count)) => format!("{path}:{start}-{}", start + count),
                (Some(start), None) => format!("{path}:{start}+"),
                _ => path.to_owned(),
            };
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: false,
            }
        }
        "edit" | "write" => {
            let path = str_field(object, &["path", "file_path"])
                .unwrap_or("?")
                .to_owned();
            ToolArguments {
                brief_single_line: first_line_trimmed(&path),
                full_text: path,
                always_expandable: false,
            }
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
        "web_fetch" => {
            let url = str_field(object, &["url"]).unwrap_or("?").to_owned();
            ToolArguments {
                brief_single_line: first_line_trimmed(&url),
                full_text: url,
                always_expandable: false,
            }
        }
        "memory" => {
            let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
            let path = str_field(object, &["path", "name", "title"]).unwrap_or("");
            let text = if path.is_empty() {
                action.to_owned()
            } else {
                format!("{action} {path}")
            };
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: false,
            }
        }
        "plan" => {
            let text = object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map(|entries| {
                    rust_i18n::t!(PLAN_ITEMS, count = entries.len().to_string()).to_string()
                })
                .unwrap_or_default();
            ToolArguments {
                brief_single_line: text.clone(),
                full_text: text,
                always_expandable: false,
            }
        }
        "ask" => {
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
                        brief_single_line: rust_i18n::t!(
                            ASK_QUESTIONS,
                            count = items.len().to_string()
                        )
                        .to_string(),
                        full_text,
                        always_expandable: !questions.is_empty(),
                    }
                } else {
                    let first = questions.first().copied().unwrap_or("");
                    ToolArguments {
                        brief_single_line: first_line_trimmed(first),
                        full_text: first.to_owned(),
                        always_expandable: first.contains('\n'),
                    }
                }
            } else {
                let question = str_field(object, &["question"]).unwrap_or("");
                ToolArguments {
                    brief_single_line: first_line_trimmed(question),
                    full_text: question.to_owned(),
                    always_expandable: question.contains('\n'),
                }
            }
        }
        "subtask" => {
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
                (Some(label), Some(task)) if label != task => {
                    format!("{agent}: {label}\n{task}")
                }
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
        _ => {
            let mut brief_pairs = Vec::new();
            let mut full_pairs = Vec::new();
            let mut any_multiline = false;
            for (key, val) in object.iter() {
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
    }
}
