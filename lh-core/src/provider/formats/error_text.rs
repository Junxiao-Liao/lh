use serde_json::Value;

const LONGEST_ERROR_CHARACTERS: usize = 4000;

pub(crate) fn error_text(body: &str) -> String {
    let named = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| named_message(&value));
    match named {
        Some(message) => shortened(&message),
        None if is_web_page(body) => page_title(body).map_or_default(shortened),
        None => shortened(body),
    }
}

fn shortened(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(LONGEST_ERROR_CHARACTERS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn named_message(value: &Value) -> Option<String> {
    let message = value
        .pointer("/error/message")
        .or_else(|| value.get("detail"))
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)?;
    let reason_behind = value
        .pointer("/error/metadata/raw")
        .and_then(Value::as_str)
        .map(error_text)
        .filter(|reason| !reason.is_empty());
    Some(match reason_behind {
        Some(reason) => format!("{message}: {reason}"),
        None => message.to_owned(),
    })
}

fn is_web_page(body: &str) -> bool {
    let start = body.trim_start();
    ["<!doctype", "<html"].iter().any(|opening| {
        start
            .get(..opening.len())
            .is_some_and(|text| text.eq_ignore_ascii_case(opening))
    })
}

fn page_title(body: &str) -> Option<&str> {
    let lowered = body.to_ascii_lowercase();
    let start = lowered.find("<title")?;
    let text = start + lowered[start..].find('>')? + 1;
    let end = text + lowered[text..].find("</title")?;
    body.get(text..end)
}
