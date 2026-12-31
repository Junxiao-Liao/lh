use serde::{Deserialize, Serialize};

use crate::{
    entry_tree::{EntryKind, MessageEntry, is_ultracode_message, with_ultracode_instruction},
    prompts::{prompt_text, render_template},
};

const SUMMARY_SYSTEM: &str = include_str!("../../prompts/compaction/summary_system.md");
const SUMMARY_USER: &str = include_str!("../../prompts/compaction/summary_user.md");
const HISTORY_SUMMARY: &str = include_str!("../../prompts/compaction/history_summary.md");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionSummaryPayload {
    pub summary: String,
    pub covered_start: i64,
    pub covered_end: i64,
    pub previous_summary: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ultracode: bool,
}

pub(crate) fn encode_summary(
    payload: &CompactionSummaryPayload,
) -> Result<String, serde_json::Error> {
    serde_json::to_string(payload)
}

pub(crate) fn decode_summary(payload: &str) -> Result<CompactionSummaryPayload, serde_json::Error> {
    serde_json::from_str(payload)
}

pub(crate) fn render_summary_message(payload: &CompactionSummaryPayload) -> String {
    let message = render_template(
        prompt_text(HISTORY_SUMMARY),
        &[("summary", &payload.summary)],
    );
    if payload.ultracode {
        with_ultracode_instruction(&message)
    } else {
        message
    }
}

pub(crate) fn asks_for_ultracode(entry: &MessageEntry) -> bool {
    is_ultracode_message(entry)
        || (entry.kind == EntryKind::CompactionSummary
            && decode_summary(&entry.payload).is_ok_and(|summary| summary.ultracode))
}

pub(super) fn summary_instruction(user_instructions: Option<&str>) -> String {
    let mut instruction = prompt_text(SUMMARY_SYSTEM).to_owned();
    if let Some(user) = user_instructions.filter(|text| !text.is_empty()) {
        instruction.push_str("\n\n");
        instruction.push_str(&render_template(
            prompt_text(SUMMARY_USER),
            &[("instructions", user)],
        ));
    }
    instruction
}
