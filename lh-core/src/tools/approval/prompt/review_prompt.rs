use rust_i18n::t;

use crate::prompts::{prompt_text, render_template};
use crate::tools::approval::{
    action::{Action, ExecutionLocation, MemoryWriteKind},
    reviewer::{ReviewError, ReviewRequest},
    strings::{REVIEWER_BAD_VERDICT, REVIEWER_NO_VERDICT},
    verdict::Verdict,
};
use crate::tools::results::{DEFAULT_OUTPUT_LIMITS, bound_head};

const REVIEWER_SYSTEM: &str = include_str!("../../../../prompts/approval/reviewer_system.md");
const REVIEWER_CONTEXT: &str = include_str!("../../../../prompts/approval/reviewer_context.md");

pub(crate) fn render_context(request: &ReviewRequest<'_>) -> String {
    let action = match request.action {
        Action::Command(command) => command.command.clone(),
        Action::Egress(egress) => {
            let location = match egress.location {
                ExecutionLocation::Sandbox => "sandbox",
                ExecutionLocation::Host => "host",
            };
            match &egress.command {
                Some(command) => {
                    format!("egress {} ({location})\ncommand:\n{command}", egress.host)
                }
                None => format!("egress {} ({location})", egress.host),
            }
        }
        Action::MemoryWrite(write) => {
            let change = match write.kind {
                MemoryWriteKind::Remember => "remember",
                MemoryWriteKind::Update => "update",
                MemoryWriteKind::Forget => "forget",
            };
            format!(
                "memory-write {change} {}\n{}",
                write.path.display(),
                write.entry_text
            )
        }
        Action::DynamicWorkflowScript(script) => {
            format!(
                "dynamic-workflow-script {}\narguments: {}\n{}",
                script.name, script.arguments, script.script
            )
        }
        Action::McpToolCall(call) => {
            format!(
                "mcp-tool-call {}.{} (read_only={})\narguments: {}",
                call.server, call.tool, call.read_only_hint, call.arguments
            )
        }
        Action::PathWrite(write) => {
            let shown = bound_head(&write.diff, &DEFAULT_OUTPUT_LIMITS);
            let cut = shown.omission.map_or_default(|omission| {
                format!("\nlines not shown: {}", omission.omitted_lines)
            });
            format!(
                "path-write {}\n{}{cut}",
                write.path.display(),
                shown.text.unwrap_or_default()
            )
        }
        Action::SubagentSpawn(spawn) => {
            format!(
                "subagent-spawn {} {}\ntask:\n{}",
                spawn.agent, spawn.model, spawn.task
            )
        }
        Action::SubagentWrite(write) => {
            format!("subagent-write {}\ntask:\n{}", write.agent, write.task)
        }
        other @ (Action::PathRead(_) | Action::DynamicWorkflowFanout(_)) => {
            format!("{} {}", other.kind(), other.resource())
        }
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
    let directory = request.working_directory.display().to_string();
    render_template(
        prompt_text(REVIEWER_CONTEXT),
        &[
            ("action", action.as_str()),
            ("directory", directory.as_str()),
            ("grants", grants.as_str()),
            ("paths", paths.as_str()),
            ("hosts", hosts.as_str()),
        ],
    )
}

pub(crate) fn render(request: &ReviewRequest<'_>) -> String {
    format!(
        "{}\n\n{}",
        prompt_text(REVIEWER_SYSTEM),
        render_context(request)
    )
}

pub(crate) fn parse(output: &str) -> Result<Verdict, ReviewError> {
    let mut lines = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let first = lines
        .next()
        .ok_or_else(|| ReviewError::UnreadableAnswer(t!(REVIEWER_NO_VERDICT).to_string()))?;
    let word = first
        .split_whitespace()
        .next()
        .unwrap_or(first)
        .to_uppercase();
    let reason = lines.next().unwrap_or("").to_owned();
    match word.as_str() {
        "ALLOW" => Ok(Verdict::allow(reason)),
        "REVIEW" => Ok(Verdict::ask(reason)),
        _ => Err(ReviewError::UnreadableAnswer(
            t!(REVIEWER_BAD_VERDICT, first = first).to_string(),
        )),
    }
}
