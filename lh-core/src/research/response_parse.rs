use std::collections::HashMap;

use serde::Deserialize;

use super::{
    citation_types::{CitationVerdictKind, StructuredReport},
    error::ResearchError,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlannedGap {
    pub id: String,
    pub description: String,
    #[serde(default = "default_priority")]
    pub priority: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlanReply {
    #[serde(default)]
    pub outline: Vec<String>,
    #[serde(default)]
    pub gaps: Vec<PlannedGap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SearchAction {
    pub query: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadAction {
    pub path: String,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub limit: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
pub struct GatherReply {
    #[serde(default)]
    pub searches: Vec<SearchAction>,
    #[serde(default)]
    pub fetches: Vec<String>,
    #[serde(default)]
    pub reads: Vec<ReadAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
pub struct ReflectReply {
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
pub struct JudgeVerdictItem {
    pub claim_index: usize,
    pub verdict: String,
    #[serde(default)]
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct JudgeReply {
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
        let after_lang = rest
            .find('\n')
            .map(|idx| &rest[idx + 1..])
            .unwrap_or(rest);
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

pub fn parse_plan_reply(raw: &str) -> Result<PlanReply, ResearchError> {
    let slice = extract_json_object(raw);
    let reply: PlanReply =
        serde_json::from_str(slice).map_err(|error| ResearchError::ModelResponse {
            stage: "plan".to_owned(),
            detail: error.to_string(),
        })?;
    if reply.gaps.is_empty() {
        return Err(ResearchError::ModelResponse {
            stage: "plan".to_owned(),
            detail: "planner must produce at least one open gap".to_owned(),
        });
    }
    Ok(reply)
}

pub fn parse_gather_reply(raw: &str) -> Result<GatherReply, ResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| ResearchError::ModelResponse {
        stage: "gather".to_owned(),
        detail: error.to_string(),
    })
}

pub fn parse_reflect_reply(raw: &str) -> Result<ReflectReply, ResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| ResearchError::ModelResponse {
        stage: "reflect".to_owned(),
        detail: error.to_string(),
    })
}

pub fn parse_report_reply(raw: &str, stage: &str) -> Result<StructuredReport, ResearchError> {
    let slice = extract_json_object(raw);
    serde_json::from_str(slice).map_err(|error| ResearchError::ModelResponse {
        stage: stage.to_owned(),
        detail: error.to_string(),
    })
}

pub fn parse_judge_reply(raw: &str) -> Result<Vec<(usize, CitationVerdictKind, String)>, ResearchError> {
    let slice = extract_json_object(raw);
    let reply: JudgeReply =
        serde_json::from_str(slice).map_err(|error| ResearchError::ModelResponse {
            stage: "verify".to_owned(),
            detail: error.to_string(),
        })?;
    let mut parsed = Vec::with_capacity(reply.verdicts.len());
    for item in reply.verdicts {
        let verdict = match item.verdict.as_str() {
            "supported" => CitationVerdictKind::Supported,
            "unsupported_attribution" | "unsupported" => CitationVerdictKind::UnsupportedAttribution,
            other => {
                return Err(ResearchError::ModelResponse {
                    stage: "verify".to_owned(),
                    detail: format!("unexpected judge verdict {other}"),
                });
            }
        };
        parsed.push((item.claim_index, verdict, item.rationale));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn parses_fenced_json_and_rejects_empty_plan() {
        let plan = parse_plan_reply(
            "```json\n{\"outline\":[\"Overview\"],\"gaps\":[{\"id\":\"g1\",\"description\":\"Find facts\",\"priority\":1}]}\n```",
        )
        .unwrap();
        assert_eq!(plan.gaps.len(), 1);
        assert!(parse_plan_reply("{\"outline\":[],\"gaps\":[]}").is_err());
    }
}
