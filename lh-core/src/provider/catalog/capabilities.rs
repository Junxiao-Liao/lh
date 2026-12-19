use serde_json::Value;

use crate::provider::ThinkingStyle;

pub fn infer_thinking(
    model_id: &str,
    item: Option<&Value>,
) -> (Vec<String>, Option<ThinkingStyle>) {
    let lower = model_id.to_ascii_lowercase();
    let base = lower
        .rsplit('/')
        .next()
        .unwrap_or(lower.as_str())
        .split(':')
        .next()
        .unwrap_or(lower.as_str());

    if let Some(value) = item
        && let Some(params) = value.get("supported_parameters").and_then(Value::as_array)
    {
        let supports_reasoning = params.iter().any(|param| {
            matches!(
                param.as_str(),
                Some("reasoning" | "reasoning_effort" | "include_reasoning" | "thinking")
            )
        });
        if supports_reasoning {
            return family_levels(base).unwrap_or_else(|| {
                (
                    effort_vec(&["low", "medium", "high"]),
                    Some(ThinkingStyle::Effort),
                )
            });
        }
        return (Vec::new(), None);
    }

    family_levels(base).unwrap_or((Vec::new(), None))
}

fn family_levels(base: &str) -> Option<(Vec<String>, Option<ThinkingStyle>)> {
    if base.starts_with("gpt-5") || base.starts_with("o3") || base.starts_with("o4") {
        return Some((
            effort_vec(&["low", "medium", "high", "xhigh"]),
            Some(ThinkingStyle::Effort),
        ));
    }
    if base.starts_with("o1") || base.starts_with("codex") {
        return Some((
            effort_vec(&["low", "medium", "high"]),
            Some(ThinkingStyle::Effort),
        ));
    }
    if base.contains("claude-opus-4")
        || base.contains("claude-sonnet-4")
        || base.contains("claude-4")
    {
        return Some((
            effort_vec(&["low", "medium", "high", "max"]),
            Some(ThinkingStyle::Effort),
        ));
    }
    if base.contains("claude-3-7") || base.contains("claude-3.7") {
        return Some((
            effort_vec(&["4096", "12288", "24576"]),
            Some(ThinkingStyle::Budget),
        ));
    }
    if base.contains("gemini-3") || base.contains("gemini-2.5") {
        return Some((
            effort_vec(&["minimal", "low", "medium", "high"]),
            Some(ThinkingStyle::Effort),
        ));
    }
    if base.contains("deepseek-r1")
        || base.contains("deepseek-reasoner")
        || base.contains("qwq")
        || base.contains("thinking")
        || base.contains("reasoner")
    {
        return Some((
            effort_vec(&["low", "medium", "high"]),
            Some(ThinkingStyle::Effort),
        ));
    }
    None
}

fn effort_vec(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}
