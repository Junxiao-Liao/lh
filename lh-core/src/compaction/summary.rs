//! The compaction summary record: its stored payload, lineage and the
//! model-facing rendering. The payload names the covered span so the original
//! records stay retrievable and a later pass can chain lineage.

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::strings::{SUMMARY_INSTRUCTION, SUMMARY_MESSAGE, SUMMARY_USER_INSTRUCTIONS};
use crate::entry_tree::EntryOrdinal;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionSummaryPayload {
    pub summary: String,
    pub covered_start: i64,
    pub covered_end: i64,
    pub previous_summary: Option<i64>,
}

impl CompactionSummaryPayload {
    pub fn covered_start(&self) -> EntryOrdinal {
        EntryOrdinal(self.covered_start)
    }

    pub fn covered_end(&self) -> EntryOrdinal {
        EntryOrdinal(self.covered_end)
    }
}

pub fn encode_summary(payload: &CompactionSummaryPayload) -> Result<String, serde_json::Error> {
    serde_json::to_string(payload)
}

pub fn decode_summary(payload: &str) -> Result<CompactionSummaryPayload, serde_json::Error> {
    serde_json::from_str(payload)
}

pub fn render_summary_message(payload: &CompactionSummaryPayload) -> String {
    t!(SUMMARY_MESSAGE, summary = payload.summary.as_str()).to_string()
}

pub fn summary_instruction(user_instructions: Option<&str>) -> String {
    let mut instruction = t!(SUMMARY_INSTRUCTION).to_string();
    if let Some(user) = user_instructions.filter(|text| !text.is_empty()) {
        instruction.push_str("\n\n");
        instruction.push_str(&t!(SUMMARY_USER_INSTRUCTIONS, instructions = user));
    }
    instruction
}