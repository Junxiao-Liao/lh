use crate::{
    dynamic_workflows::{engine::DynamicWorkflowOutcome, primitives::AgentFailure},
    prompts::{on_one_line, prompt_text, render_template},
    session_events::DynamicWorkflowRunState,
};

const REPORT: &str = include_str!("../../../prompts/dynamic_workflow/run_report.md");
const FAILED_AGENTS: &str = include_str!("../../../prompts/dynamic_workflow/failed_agents.md");
const SCRIPT_FAILED: &str = include_str!("../../../prompts/dynamic_workflow/script_failed.md");
const INTERRUPTED: &str = include_str!("../../../prompts/dynamic_workflow/interrupted.md");
const MOST_SHOWN_FAILURES: usize = 10;
const LONGEST_LABEL: usize = 80;
const LONGEST_REASON: usize = 240;
const CUT: &str = " … ";

pub(super) fn run_report(outcome: &DynamicWorkflowOutcome, state: &str) -> String {
    let unfinished = match outcome.state {
        DynamicWorkflowRunState::Failed => Some(SCRIPT_FAILED),
        DynamicWorkflowRunState::Interrupted => Some(INTERRUPTED),
        DynamicWorkflowRunState::Running | DynamicWorkflowRunState::Completed => None,
    }
    .map(|template| {
        let kept = outcome.kept_reports.to_string();
        render_template(prompt_text(template), &[("kept", &kept)])
    });
    let failed = (!outcome.failures.is_empty()).then(|| failed_agents(outcome));
    let notes = failed
        .into_iter()
        .chain(unfinished)
        .map(|note| note + "\n")
        .collect::<String>();
    render_template(
        prompt_text(REPORT),
        &[
            ("run_id", outcome.run_id.as_str()),
            ("state", state),
            ("notes", &notes),
            ("result", outcome.result.as_deref().unwrap_or_default()),
        ],
    )
}

fn failed_agents(outcome: &DynamicWorkflowOutcome) -> String {
    let failures = &outcome.failures;
    let hidden = failures.len().saturating_sub(MOST_SHOWN_FAILURES);
    let lines: Vec<String> = failures
        .iter()
        .take(MOST_SHOWN_FAILURES)
        .map(|AgentFailure { label, reason }| {
            let label = shortened(label, LONGEST_LABEL);
            format!("- {label}: {}", shortened(reason, LONGEST_REASON))
        })
        .chain((hidden > 0).then(|| format!("- … {hidden} more")))
        .collect();
    render_template(
        prompt_text(FAILED_AGENTS),
        &[
            ("failed", &failures.len().to_string()),
            ("called", &outcome.answered_calls.to_string()),
            ("agents", &lines.join("\n")),
        ],
    )
}

fn shortened(text: &str, longest: usize) -> String {
    let text = on_one_line(text);
    let count = text.chars().count();
    if count <= longest {
        return text;
    }
    let kept = longest - CUT.chars().count();
    let start: String = text.chars().take(kept / 2).collect();
    let end: String = text.chars().skip(count - (kept - kept / 2)).collect();
    start + CUT + &end
}
