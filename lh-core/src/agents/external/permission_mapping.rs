//! Pure mapping of a parent-gate decision onto the harness's offered
//! permission options, by kind and never by position or name. Allow prefers
//! the narrower allow_once; deny prefers reject_once; no matching option
//! answers cancelled, never an invented grant.

use agent_client_protocol::{v1, v2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    Other,
}

pub fn select_option_id<'a>(allow: bool, options: &[(OptionKind, &'a str)]) -> Option<&'a str> {
    let preferred = if allow {
        [OptionKind::AllowOnce, OptionKind::AllowAlways]
    } else {
        [OptionKind::RejectOnce, OptionKind::RejectAlways]
    };
    preferred.iter().find_map(|kind| {
        options
            .iter()
            .find(|(option_kind, _)| option_kind == kind)
            .map(|(_, id)| *id)
    })
}

pub fn v1_option_kind(kind: &v1::schema::PermissionOptionKind) -> OptionKind {
    match kind {
        v1::schema::PermissionOptionKind::AllowOnce => OptionKind::AllowOnce,
        v1::schema::PermissionOptionKind::AllowAlways => OptionKind::AllowAlways,
        v1::schema::PermissionOptionKind::RejectOnce => OptionKind::RejectOnce,
        v1::schema::PermissionOptionKind::RejectAlways => OptionKind::RejectAlways,
        _ => OptionKind::Other,
    }
}

pub fn v2_option_kind(kind: &v2::schema::PermissionOptionKind) -> OptionKind {
    match kind {
        v2::schema::PermissionOptionKind::AllowOnce => OptionKind::AllowOnce,
        v2::schema::PermissionOptionKind::AllowAlways => OptionKind::AllowAlways,
        v2::schema::PermissionOptionKind::RejectOnce => OptionKind::RejectOnce,
        v2::schema::PermissionOptionKind::RejectAlways => OptionKind::RejectAlways,
        _ => OptionKind::Other,
    }
}

const DESCRIPTION_LIMIT: usize = 4000;

/// The v1 prompt subject: the tool call's title and its textual content, so
/// the reviewer and the user judge the operation, not just a name.
pub fn v1_subject(request: &v1::schema::RequestPermissionRequest) -> (String, String) {
    let fields = &request.tool_call.fields;
    let title = fields
        .title
        .clone()
        .or_else(|| fields.name.clone())
        .unwrap_or_else(|| "tool call".to_owned());
    let mut description = String::new();
    if let Some(content) = &fields.content {
        for item in content {
            match item {
                v1::schema::ToolCallContent::Content(block) => {
                    if let v1::schema::ContentBlock::Text(text) = &block.content {
                        description.push_str(&text.text);
                        description.push('\n');
                    }
                }
                v1::schema::ToolCallContent::Diff(diff) => {
                    description.push_str(&format!(
                        "diff {}\n{}\n",
                        diff.path.display(),
                        diff.new_text
                    ));
                }
                _ => {}
            }
        }
    }
    if description.trim().is_empty() {
        description = serde_json::to_string(&request.tool_call).unwrap_or_default();
    }
    (title, truncate_description(description))
}

/// The v2 prompt subject carries its own title and description.
pub fn v2_subject(request: &v2::schema::RequestPermissionRequest) -> (String, String) {
    let description = request
        .description
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| {
            request
                .subject
                .as_ref()
                .and_then(|subject| serde_json::to_string(subject).ok())
                .unwrap_or_default()
        });
    (request.title.clone(), truncate_description(description))
}

fn truncate_description(text: String) -> String {
    text.chars().take(DESCRIPTION_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn allow_prefers_once_over_always() {
        let options = [
            (OptionKind::AllowAlways, "always"),
            (OptionKind::AllowOnce, "once"),
        ];
        assert_eq!(select_option_id(true, &options), Some("once"));
        assert_eq!(
            select_option_id(true, &[(OptionKind::AllowAlways, "always")]),
            Some("always")
        );
    }

    #[test]
    fn deny_prefers_reject_once_and_never_selects_an_allow_option() {
        let options = [
            (OptionKind::AllowOnce, "once"),
            (OptionKind::RejectOnce, "no"),
            (OptionKind::RejectAlways, "never"),
        ];
        assert_eq!(select_option_id(false, &options), Some("no"));
        assert_eq!(
            select_option_id(false, &[(OptionKind::AllowOnce, "once")]),
            None
        );
        assert_eq!(select_option_id(true, &[(OptionKind::Other, "x")]), None);
    }
}