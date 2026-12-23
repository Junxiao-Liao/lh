use super::format::{first_line_compact, str_field};
use crate::transcript::strings::{ASK_QUESTIONS, PLAN_ITEMS};

pub fn summarize_tool(tool_name: &str, operation: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(operation) else {
        return format!("{tool_name} {}", first_line_compact(operation, 72));
    };
    let Some(object) = value.as_object() else {
        return format!("{tool_name} {}", first_line_compact(operation, 72));
    };
    match tool_name {
        "bash" => object
            .get("command")
            .and_then(serde_json::Value::as_str)
            .map_or_else(
                || "bash".to_owned(),
                |cmd| format!("bash {}", first_line_compact(cmd, 80)),
            ),
        "read" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            let offset = object.get("offset").and_then(serde_json::Value::as_u64);
            let limit = object.get("limit").and_then(serde_json::Value::as_u64);
            match (offset, limit) {
                (Some(start), Some(count)) => format!("read {path}:{start}-{}", start + count),
                (Some(start), None) => format!("read {path}:{start}+"),
                _ => format!("read {path}"),
            }
        }
        "edit" | "write" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            format!("{tool_name} {path}")
        }
        "web_search" => {
            let query = str_field(object, &["query", "q"]).unwrap_or("?");
            format!("web_search \"{query}\"")
        }
        "web_fetch" => {
            let url = str_field(object, &["url"]).unwrap_or("?");
            format!("web_fetch {url}")
        }
        "memory" => {
            let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
            let path = str_field(object, &["path", "name", "title"]).unwrap_or("");
            if path.is_empty() {
                format!("memory {action}")
            } else {
                format!("memory {action} {path}")
            }
        }
        "plan" => {
            let count = object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map(Vec::len);
            match count {
                Some(n) => format!("plan {}", rust_i18n::t!(PLAN_ITEMS, count = n.to_string())),
                None => "plan".to_owned(),
            }
        }
        "ask" => {
            if let Some(items) = object
                .get("questions")
                .and_then(serde_json::Value::as_array)
            {
                let first = items
                    .first()
                    .and_then(serde_json::Value::as_object)
                    .and_then(|item| str_field(item, &["question"]))
                    .unwrap_or("");
                if items.len() > 1 {
                    format!(
                        "ask {}",
                        rust_i18n::t!(ASK_QUESTIONS, count = items.len().to_string())
                    )
                } else if first.is_empty() {
                    "ask".to_owned()
                } else {
                    format!("ask {}", first_line_compact(first, 72))
                }
            } else {
                let question = str_field(object, &["question"]).unwrap_or("");
                if question.is_empty() {
                    "ask".to_owned()
                } else {
                    format!("ask {}", first_line_compact(question, 72))
                }
            }
        }
        "subtask" => {
            let agent = str_field(object, &["agent"]).unwrap_or("agent");
            let task = str_field(object, &["label", "task"]).unwrap_or("");
            if task.is_empty() {
                format!("subtask {agent}")
            } else {
                format!("subtask {agent}: {}", first_line_compact(task, 50))
            }
        }
        _ => {
            let mut pairs = Vec::new();
            for (key, val) in object.iter().take(2) {
                let text = match val {
                    serde_json::Value::String(s) => first_line_compact(s, 36),
                    other => first_line_compact(&other.to_string(), 24),
                };
                pairs.push(format!("{key}={text}"));
            }
            if pairs.is_empty() {
                tool_name.to_owned()
            } else {
                format!("{tool_name} {}", pairs.join(" "))
            }
        }
    }
}
