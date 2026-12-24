use crate::prompts::{render_template, section};
use crate::provider::{ModelMessage, ModelRequest, ResponseFormat};

use crate::deep_research::{
    budget::BudgetSnapshot,
    citation_check::PendingAttributionCheck,
    citation_types::{ClaimVerification, StructuredReport},
    types::{DepthProfile, GapRecord, PassageRecord, RetainedPassage},
};

const PLAN_FILE: &str = include_str!("../../../prompts/deep_research/plan.md");
const GATHER_FILE: &str = include_str!("../../../prompts/deep_research/gather.md");
const REFLECT_FILE: &str = include_str!("../../../prompts/deep_research/reflect.md");
const SYNTHESIZE_FILE: &str = include_str!("../../../prompts/deep_research/synthesize.md");
const JUDGE_FILE: &str = include_str!("../../../prompts/deep_research/judge.md");
const REPAIR_FILE: &str = include_str!("../../../prompts/deep_research/repair.md");

fn json_request(model: &str, thinking: f64, system: &str, user: String) -> ModelRequest {
    ModelRequest {
        model: model.to_owned(),
        system: vec![system.to_owned()],
        messages: vec![ModelMessage::User { text: user }],
        tools: Vec::new(),
        thinking,
        response_format: Some(ResponseFormat::JsonObject),
        ..Default::default()
    }
}

fn parent_context_block(file: &str, context_brief: Option<&str>) -> String {
    match context_brief {
        Some(text) => format!(
            "\n{}\n",
            render_template(section(file, "ParentContext"), &[("context", text)])
        ),
        None => String::new(),
    }
}

fn budget_warning(file: &str, reached: bool) -> String {
    if reached {
        format!("\n{}", section(file, "BudgetWarning"))
    } else {
        String::new()
    }
}

fn tool_list(tools: &[String]) -> String {
    if tools.is_empty() {
        "none".to_owned()
    } else {
        tools.join(", ")
    }
}

pub(crate) struct PlanRequestInput<'a> {
    pub model: &'a str,
    pub thinking: f64,
    pub question: &'a str,
    pub context_brief: Option<&'a str>,
    pub profile: DepthProfile,
    pub search_tools: &'a [String],
    pub fetch_tools: &'a [String],
}

pub(crate) fn build_plan_request(input: &PlanRequestInput<'_>) -> ModelRequest {
    let PlanRequestInput {
        model,
        thinking,
        question,
        context_brief,
        profile,
        search_tools,
        fetch_tools,
    } = input;
    let context_block = parent_context_block(PLAN_FILE, *context_brief);
    let max_rounds = profile.max_rounds.to_string();
    let search = tool_list(search_tools);
    let fetch = tool_list(fetch_tools);
    let user = render_template(
        section(PLAN_FILE, "User"),
        &[
            ("question", *question),
            ("context_block", context_block.as_str()),
            ("depth", profile.depth.as_str()),
            ("output_shape", profile.output_shape),
            ("max_rounds", max_rounds.as_str()),
            ("search_tools", search.as_str()),
            ("fetch_tools", fetch.as_str()),
        ],
    );
    json_request(model, *thinking, section(PLAN_FILE, "System"), user)
}

pub(crate) struct GatherRequestInput<'a> {
    pub model: &'a str,
    pub thinking: f64,
    pub question: &'a str,
    pub gap: &'a GapRecord,
    pub context_brief: Option<&'a str>,
    pub search_tools: &'a [String],
    pub fetch_tools: &'a [String],
    pub known_sources: &'a [String],
    pub existing_passages: &'a [PassageRecord],
    pub budget: BudgetSnapshot,
    pub max_fetches: usize,
}

pub(crate) fn build_gather_request(input: &GatherRequestInput<'_>) -> ModelRequest {
    let GatherRequestInput {
        model,
        thinking,
        question,
        gap,
        context_brief,
        search_tools,
        fetch_tools,
        known_sources,
        existing_passages,
        budget,
        max_fetches,
    } = input;
    let context_block = parent_context_block(GATHER_FILE, *context_brief);
    let warn_note = budget_warning(GATHER_FILE, budget.soft_warn_reached());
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
    let search = tool_list(search_tools);
    let fetch = tool_list(fetch_tools);
    let known = tool_list(known_sources);
    let existing = if existing_list.is_empty() {
        "none".to_owned()
    } else {
        existing_list.join("\n")
    };
    let max_fetches = max_fetches.to_string();
    let user = render_template(
        section(GATHER_FILE, "User"),
        &[
            ("question", *question),
            ("context_block", context_block.as_str()),
            ("gap_id", gap.gap_id.as_str()),
            ("gap_description", gap.description.as_str()),
            ("search_tools", search.as_str()),
            ("fetch_tools", fetch.as_str()),
            ("max_fetches", max_fetches.as_str()),
            ("known_sources", known.as_str()),
            ("existing_passages", existing.as_str()),
            ("budget_warning", warn_note.as_str()),
        ],
    );
    json_request(model, *thinking, section(GATHER_FILE, "System"), user)
}

pub(crate) struct ReflectRequestInput<'a> {
    pub model: &'a str,
    pub thinking: f64,
    pub question: &'a str,
    pub round: u32,
    pub gaps: &'a [GapRecord],
    pub passages: &'a [RetainedPassage],
    pub budget: BudgetSnapshot,
}

pub(crate) fn build_reflect_request(input: &ReflectRequestInput<'_>) -> ModelRequest {
    let ReflectRequestInput {
        model,
        thinking,
        question,
        round,
        gaps,
        passages,
        budget,
    } = input;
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
    let warn_note = budget_warning(REFLECT_FILE, budget.soft_warn_reached());
    let round = round.to_string();
    let remaining = budget.exploration_remaining().to_string();
    let gap_text = gap_lines.join("\n");
    let passage_text = if passage_lines.is_empty() {
        "none".to_owned()
    } else {
        passage_lines.join("\n")
    };
    let user = render_template(
        section(REFLECT_FILE, "User"),
        &[
            ("question", *question),
            ("round", round.as_str()),
            ("exploration_remaining", remaining.as_str()),
            ("gaps", gap_text.as_str()),
            ("passages", passage_text.as_str()),
            ("budget_warning", warn_note.as_str()),
        ],
    );
    json_request(model, *thinking, section(REFLECT_FILE, "System"), user)
}

pub(crate) struct SynthesizeRequestInput<'a> {
    pub model: &'a str,
    pub thinking: f64,
    pub question: &'a str,
    pub context_brief: Option<&'a str>,
    pub profile: DepthProfile,
    pub outline: &'a [String],
    pub passages: &'a [RetainedPassage],
    pub stop_reason: &'a str,
}

pub(crate) fn build_synthesize_request(input: &SynthesizeRequestInput<'_>) -> ModelRequest {
    let SynthesizeRequestInput {
        model,
        thinking,
        question,
        context_brief,
        profile,
        outline,
        passages,
        stop_reason,
    } = input;
    let context_block = parent_context_block(SYNTHESIZE_FILE, *context_brief);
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
    let outline_text = if outline.is_empty() {
        "none".to_owned()
    } else {
        outline.join(" | ")
    };
    let passage_text = if passage_blocks.is_empty() {
        "none".to_owned()
    } else {
        passage_blocks.join("\n\n")
    };
    let user = render_template(
        section(SYNTHESIZE_FILE, "User"),
        &[
            ("question", question),
            ("context_block", context_block.as_str()),
            ("depth", profile.depth.as_str()),
            ("output_shape", profile.output_shape),
            ("stop_reason", stop_reason),
            ("outline", outline_text.as_str()),
            ("passages", passage_text.as_str()),
        ],
    );
    json_request(model, *thinking, section(SYNTHESIZE_FILE, "System"), user)
}

pub(crate) fn build_judge_request(
    model: &str,
    thinking: f64,
    checks: &[PendingAttributionCheck],
) -> ModelRequest {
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
    let user = render_template(
        section(JUDGE_FILE, "User"),
        &[("claims", blocks.join("\n").as_str())],
    );
    json_request(model, thinking, section(JUDGE_FILE, "System"), user)
}

pub(crate) fn build_repair_request(
    model: &str,
    thinking: f64,
    question: &str,
    previous_report: &StructuredReport,
    rejected: &[&ClaimVerification],
    passages: &[RetainedPassage],
) -> ModelRequest {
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
    let rejected_text = rejected_lines.join("\n");
    let passage_text = passage_blocks.join("\n\n");
    let user = render_template(
        section(REPAIR_FILE, "User"),
        &[
            ("question", question),
            ("rejected_claims", rejected_text.as_str()),
            ("previous_report", previous_json.as_str()),
            ("passages", passage_text.as_str()),
        ],
    );
    json_request(model, thinking, section(REPAIR_FILE, "System"), user)
}
