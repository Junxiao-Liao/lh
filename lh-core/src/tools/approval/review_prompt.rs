//! Pure rendering of a review request into model input and parsing of the
//! language model's verdict. The context block is shared by both reviewer
//! backends; the language verdict is a first line `ALLOW` or `REVIEW` with an
//! optional one-line reason — structured without JSON to reduce parse failures.
//! The action text is untrusted data and cannot raise its own verdict.

use rust_i18n::t;

use super::{
    reviewer::{ReviewError, ReviewRequest},
    strings::{REVIEWER_CONTEXT, REVIEWER_INSTRUCTION},
    verdict::Verdict,
};

/// The action and its limited context, without any verdict instruction. The
/// decision-model backend uses this as its evidence.
pub fn render_context(request: &ReviewRequest<'_>) -> String {
    let action = match request.action {
        super::action::Action::Command(command) => command.command.clone(),
        super::action::Action::MemoryWrite(write) => {
            format!("memory-write {}\n{}", write.path.display(), write.entry_text)
        }
        super::action::Action::WorkflowScript(script) => {
            format!(
                "workflow-script {}\narguments: {}\n{}",
                script.name, script.arguments, script.script
            )
        }
        super::action::Action::ExternalPermission(permission) => {
            format!(
                "external-permission {} (child {})\n{}\n{}",
                permission.agent,
                permission.child_id.as_str(),
                permission.title,
                permission.description
            )
        }
        other => format!("{} {}", other.kind(), other.resource()),
    };
    let grants = request
        .grants
        .iter()
        .map(|grant| format!("{:?}", grant.key))
        .collect::<Vec<_>>()
        .join("; ");
    let paths = request
        .recent_paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let hosts = request.recent_hosts.join(", ");
    t!(
        REVIEWER_CONTEXT,
        action = action.as_str(),
        directory = request.working_directory.display().to_string(),
        grants = grants.as_str(),
        paths = paths.as_str(),
        hosts = hosts.as_str()
    )
    .to_string()
}

/// The full language-model prompt: the instruction followed by the context.
pub fn render(request: &ReviewRequest<'_>) -> String {
    format!(
        "{}\n\n{}",
        t!(REVIEWER_INSTRUCTION),
        render_context(request)
    )
}

pub fn parse(output: &str) -> Result<Verdict, ReviewError> {
    let mut lines = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let first = lines
        .next()
        .ok_or_else(|| ReviewError::new("the reviewer returned no verdict"))?;
    let word = first
        .split_whitespace()
        .next()
        .unwrap_or(first)
        .to_uppercase();
    let reason = lines.next().unwrap_or("").to_owned();
    match word.as_str() {
        "ALLOW" => Ok(Verdict::allow(reason)),
        "REVIEW" => Ok(Verdict::ask(reason)),
        _ => Err(ReviewError::new(format!(
            "the reviewer returned an unrecognized verdict: {first}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::approval::verdict::VerdictKind;

    #[test]
    fn allow_and_review_parse_with_optional_reasons() {
        assert_eq!(
            parse("ALLOW\nread-only").unwrap().kind(),
            VerdictKind::Allow
        );
        assert_eq!(parse("ALLOW").unwrap().reason(), "");
        assert_eq!(
            parse("REVIEW\ndestructive").unwrap().kind(),
            VerdictKind::Ask
        );
        assert_eq!(parse("REVIEW").unwrap().reason(), "");
        assert_eq!(parse("  allow  ").unwrap().kind(), VerdictKind::Allow);
    }

    #[test]
    fn a_malformed_or_empty_verdict_fails() {
        assert!(parse("").is_err());
        assert!(parse("maybe").is_err());
        assert!(parse("{\"verdict\":\"allow\"}").is_err());
    }
}
