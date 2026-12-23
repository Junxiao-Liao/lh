use std::collections::HashMap;

use serde::Deserialize;

use crate::deep_research::{
    citation_types::{CitationVerdictKind, StructuredReport},
    error::DeepResearchError,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct PlannedGap {
    pub id: String,
    pub description: String,
    #[serde(default = "default_priority")]
    pub priority: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct PlanReply {
    #[serde(default)]
    pub outline: Vec<String>,
    #[serde(default)]
    pub gaps: Vec<PlannedGap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct SearchAction {
    pub query: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct ReadAction {
    pub path: String,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub limit: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
pub(crate) struct GatherReply {
    #[serde(default)]
    pub searches: Vec<SearchAction>,
    #[serde(default)]
    pub fetches: Vec<String>,
    #[serde(default)]
    pub reads: Vec<ReadAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
pub(crate) struct ReflectReply {
    #[serde(default)]
    pub answered_gap_ids: Vec<String>,
    #[serde(default)]
    pub unanswerable: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub new_gaps: Vec<PlannedGap>,
    #[serde(default)]
    pub gap_notes: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct JudgeVerdictItem {
    pub claim_index: usize,
    pub verdict: String,
    #[serde(default)]
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct JudgeReply {
    #[serde(default)]
    pub verdicts: Vec<JudgeVerdictItem>,
}

fn default_priority() -> u32 {
    1
}

fn default_search_limit() -> usize {
    5
}

fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map_or(rest, |idx| &rest[idx + 1..]);
        if let Some(end) = after_lang.rfind("```") {
            return after_lang[..end].trim();
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start <= end
    {
        return &trimmed[start..=end];
    }
    trimmed
}

pub(crate) fn parse_plan_reply(raw: &str) -> Result<PlanReply, DeepResearchError> {
    let slice = extract_json_object(raw);
    let reply: PlanReply =
        serde_json::from_str(slice).map_err(|error| DeepResearchError::ModelResponse {
            stage: "plan".to_owned(),
            detail: error.to_string(),
        })?;
    if reply.gaps.is_empty() {
        return Err(DeepResearchError::ModelResponse {
            stage: "plan".to_owned(),
            detail: "planner must produce at least one open gap".to_owned(),
        });
    }
    Ok(reply)
}

pub(crate) fn parse_gather_reply(raw: &str) -> Result<GatherReply, DeepResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| DeepResearchError::ModelResponse {
        stage: "gather".to_owned(),
        detail: error.to_string(),
    })
}

pub(crate) fn parse_reflect_reply(raw: &str) -> Result<ReflectReply, DeepResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| DeepResearchError::ModelResponse {
        stage: "reflect".to_owned(),
        detail: error.to_string(),
    })
}

pub(crate) fn parse_report_reply(
    raw: &str,
    stage: &str,
) -> Result<StructuredReport, DeepResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| DeepResearchError::ModelResponse {
        stage: stage.to_owned(),
        detail: error.to_string(),
    })
}

pub(crate) fn parse_judge_reply(
    raw: &str,
) -> Result<Vec<(usize, CitationVerdictKind, String)>, DeepResearchError> {
    let slice = extract_json_object(raw);
    let reply: JudgeReply =
        serde_json::from_str(slice).map_err(|error| DeepResearchError::ModelResponse {
            stage: "verify".to_owned(),
            detail: error.to_string(),
        })?;
    let mut parsed = Vec::with_capacity(reply.verdicts.len());
    for item in reply.verdicts {
        let verdict = match item.verdict.as_str() {
            "supported" => CitationVerdictKind::Supported,
            "unsupported_attribution" | "unsupported" => {
                CitationVerdictKind::UnsupportedAttribution
            }
            other => {
                return Err(DeepResearchError::ModelResponse {
                    stage: "verify".to_owned(),
                    detail: format!("unexpected judge verdict {other}"),
                });
            }
        };
        parsed.push((item.claim_index, verdict, item.rationale));
    }
    Ok(parsed)
}
