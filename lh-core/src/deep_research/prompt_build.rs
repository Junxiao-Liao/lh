use crate::provider::{ModelMessage, ModelRequest, ResponseFormat};

use super::{
    budget::BudgetSnapshot,
    citation_check::PendingAttributionCheck,
    citation_types::{ClaimVerification, StructuredReport},
    types::{DepthProfile, GapRecord, PassageRecord, RetainedPassage},
};

pub fn build_plan_request(
    model: &str,
    thinking: f64,
    question: &str,
    context_brief: Option<&str>,
    profile: DepthProfile,
    search_tools: &[String],
    fetch_tools: &[String],
) -> ModelRequest {
    let system = "You are a deep research planner. Reply with one valid JSON object only, no prose outside JSON. \
Schema: {\"outline\": [\"section heading\"], \"gaps\": [{\"id\": \"g1\", \"description\": \"...\", \"priority\": 1}]}. \
Keep gaps concrete, orthogonal, and sized to the requested depth."
        .to_owned();
    let context_block = context_brief
        .map(|text| format!("\nParent context:\n{text}\n"))
        .unwrap_or_default();
    let user = format!(
        "Question: {question}{context_block}\nDepth: {} ({})\nMax rounds: {}\nConfigured search tools: {}\nConfigured fetch tools: {}\nWorkspace read tool: available",
        profile.depth.as_str(),
        profile.output_shape,
        profile.max_rounds,
        if search_tools.is_empty() {
            "none".to_owned()
        } else {
            search_tools.join(", ")
        },
        if fetch_tools.is_empty() {
            "none".to_owned()
        } else {
            fetch_tools.join(", ")
        },
    );
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_gather_request(
    model: &str,
    thinking: f64,
    question: &str,
    gap: &GapRecord,
    context_brief: Option<&str>,
    search_tools: &[String],
    fetch_tools: &[String],
    known_sources: &[String],
    existing_passages: &[PassageRecord],
    budget: BudgetSnapshot,
    max_fetches: usize,
) -> ModelRequest {
    let system = "You are a read-only deep research scout. Propose concrete search, fetch, or workspace read actions to gather primary evidence for the assigned gap. \
Reply with one valid JSON object only. \
Schema: {\"searches\": [{\"query\": \"...\", \"scope\": null, \"limit\": 5}], \"fetches\": [\"https://...\"], \"reads\": [{\"path\": \"relative/path\", \"offset\": null, \"limit\": null}]}. \
Never repeat URLs already listed in known_sources. Only emit searches if search tools are available; only emit fetches if fetch tools are available."
        .to_owned();
    let warn_note = if budget.soft_warn_reached() {
        "\nBudget warning: exploration budget is nearly exhausted; select only the highest-value action."
    } else {
        ""
    };
    let context_block = context_brief
        .map(|text| format!("\nParent context:\n{text}\n"))
        .unwrap_or_default();
    let existing_list: Vec<String> = existing_passages
        .iter()
        .take(20)
        .map(|record| {
            format!(
                "- {} ({})",
                record.passage_id.as_str(),
                record.canonical_locator
            )
        })
        .collect();
    let user = format!(
        "Question: {question}{context_block}\nAssigned gap [{}]: {}\nAvailable search tools: {}\nAvailable fetch tools: {}\nMax fetches this round: {max_fetches}\nKnown sources (do not refetch): {}\nRetained passages so far:\n{}{warn_note}",
        gap.gap_id,
        gap.description,
        if search_tools.is_empty() {
            "none".to_owned()
        } else {
            search_tools.join(", ")
        },
        if fetch_tools.is_empty() {
            "none".to_owned()
        } else {
            fetch_tools.join(", ")
        },
        if known_sources.is_empty() {
            "none".to_owned()
        } else {
            known_sources.join(", ")
        },
        if existing_list.is_empty() {
            "none".to_owned()
        } else {
            existing_list.join("\n")
        },
    );
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

pub fn build_reflect_request(
    model: &str,
    thinking: f64,
    question: &str,
    round: u32,
    gaps: &[GapRecord],
    passages: &[RetainedPassage],
    budget: BudgetSnapshot,
) -> ModelRequest {
    let system = "You are a deep research reflector. Review the open gaps and retained passages. \
Reply with one valid JSON object only. \
Schema: {\"answered_gap_ids\": [\"g1\"], \"unanswerable\": false, \"reason\": \"...\", \"new_gaps\": [{\"id\": \"g3\", \"description\": \"...\", \"priority\": 2}], \"gap_notes\": {\"g1\": \"brief note referencing passage IDs\"}}. \
Cap new_gaps to at most 2 genuinely necessary follow-ups. Set unanswerable=true only if evidence shows the question cannot be answered with available sources."
        .to_owned();
    let gap_lines: Vec<String> = gaps
        .iter()
        .map(|gap| {
            format!(
                "- {} [{}] (priority {}): {}",
                gap.gap_id,
                gap.status.as_str(),
                gap.priority,
                gap.description
            )
        })
        .collect();
    let passage_lines: Vec<String> = passages
        .iter()
        .map(|passage| {
            let preview: String = passage.text.chars().take(400).collect();
            format!(
                "[{}] ({}): {}",
                passage.record.passage_id.as_str(),
                passage.record.canonical_locator,
                preview
            )
        })
        .collect();
    let warn_note = if budget.soft_warn_reached() {
        "\nBudget warning: exploration budget is above 85%; avoid adding new gaps unless critical."
    } else {
        ""
    };
    let user = format!(
        "Question: {question}\nCompleted round: {round}\nExploration tokens remaining: {}\nGaps:\n{}\nRetained passages:\n{}{warn_note}",
        budget.exploration_remaining(),
        gap_lines.join("\n"),
        if passage_lines.is_empty() {
            "none".to_owned()
        } else {
            passage_lines.join("\n")
        },
    );
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_synthesize_request(
    model: &str,
    thinking: f64,
    question: &str,
    context_brief: Option<&str>,
    profile: DepthProfile,
    outline: &[String],
    passages: &[RetainedPassage],
    stop_reason: &str,
) -> ModelRequest {
    let system = "You are a deep research synthesizer. Write a structured report grounded strictly in the provided retained passages. \
Every claim MUST cite one or more passage IDs from the provided list; never invent passage IDs or facts not supported by the cited passage. \
Reply with one valid JSON object only. \
Schema: {\"summary\": \"...\", \"sections\": [{\"heading\": \"...\", \"claims\": [{\"text\": \"...\", \"citations\": [{\"passage_id\": \"p-12345678\", \"quote\": \"optional verbatim excerpt\"}]}]}], \"limitations\": [\"...\"]}."
        .to_owned();
    let context_block = context_brief
        .map(|text| format!("\nParent context:\n{text}\n"))
        .unwrap_or_default();
    let passage_blocks: Vec<String> = passages
        .iter()
        .map(|passage| {
            format!(
                "=== {} ({}) ===\n{}",
                passage.record.passage_id.as_str(),
                passage.record.canonical_locator,
                passage.text
            )
        })
        .collect();
    let user = format!(
        "Question: {question}{context_block}\nDepth: {} ({})\nExploration stop reason: {stop_reason}\nOutline: {}\nRetained passages:\n{}",
        profile.depth.as_str(),
        profile.output_shape,
        if outline.is_empty() {
            "none".to_owned()
        } else {
            outline.join(" | ")
        },
        if passage_blocks.is_empty() {
            "none".to_owned()
        } else {
            passage_blocks.join("\n\n")
        },
    );
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

pub fn build_judge_request(
    model: &str,
    thinking: f64,
    checks: &[PendingAttributionCheck],
) -> ModelRequest {
    let system = "You are a strict offline citation attribution judge. For each claim, decide whether the provided cited passage text(s) actually support the claim. \
Note that attribution checks passage entailment only, not independent factual truth. \
Reply with one valid JSON object only. \
Schema: {\"verdicts\": [{\"claim_index\": 0, \"verdict\": \"supported\" | \"unsupported_attribution\", \"rationale\": \"short reason\"}]}."
        .to_owned();
    let mut blocks = Vec::new();
    for check in checks {
        let mut passage_block = String::new();
        for (id, text) in &check.passages {
            passage_block.push_str(&format!("  [{id}]: {text}\n"));
        }
        blocks.push(format!(
            "Claim #{idx} (section: {section}): {claim}\nCited passages:\n{passage_block}",
            idx = check.claim_index,
            section = check.section_heading,
            claim = check.claim_text,
        ));
    }
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User {
            text: blocks.join("\n"),
        }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

pub fn build_repair_request(
    model: &str,
    thinking: f64,
    question: &str,
    previous_report: &StructuredReport,
    rejected: &[&ClaimVerification],
    passages: &[RetainedPassage],
) -> ModelRequest {
    let system = "You are repairing citation attribution issues in a structured deep research report. \
Fix every rejected claim by citing a genuinely supporting retained passage ID, qualifying the claim to match the passage, or removing the unsupported claim. \
Never invent passage IDs. Reply with one valid JSON object matching the exact same report schema."
        .to_owned();
    let rejected_lines: Vec<String> = rejected
        .iter()
        .map(|claim| {
            format!(
                "- [{}] {}: {} ({})",
                claim.section_heading,
                claim.claim_text,
                claim.verdict.as_str(),
                claim.rationale
            )
        })
        .collect();
    let passage_blocks: Vec<String> = passages
        .iter()
        .map(|passage| {
            format!(
                "=== {} ({}) ===\n{}",
                passage.record.passage_id.as_str(),
                passage.record.canonical_locator,
                passage.text
            )
        })
        .collect();
    let previous_json = serde_json::to_string(previous_report).unwrap_or_default();
    let user = format!(
        "Question: {question}\nRejected claims:\n{}\nPrevious report JSON:\n{previous_json}\nRetained passages:\n{}",
        rejected_lines.join("\n"),
        passage_blocks.join("\n\n"),
    );
    ModelRequest {
        model: model.to_owned(),
        system: vec![system],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}
