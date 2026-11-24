use std::{collections::HashMap, path::Path};

use crate::{
    provider::{Provider, Usage},
    store::TimestampMs,
};

use super::{
    budget::charge_tokens,
    citation_check::{ATTRIBUTION_NOTE, check_structure},
    citation_types::{CitationVerdictKind, StructuredReport, VerificationReport},
    error::ResearchError,
    passage_io::read_passage_text,
    prompt_build::build_judge_request,
    response_parse::parse_judge_reply,
    store::ResearchStore,
    types::{PassageRecord, SourceRecord, StepRecord, StepState},
};

pub struct JudgeOutcome {
    pub report: VerificationReport,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
    pub executed_model_call: bool,
}

#[allow(clippy::too_many_arguments)]
pub async fn verify_report(
    workspace_root: &Path,
    store: &ResearchStore,
    provider: &dyn Provider,
    model: &str,
    pass_number: u32,
    structured: &StructuredReport,
    passages: &[PassageRecord],
    sources: &[SourceRecord],
    now: TimestampMs,
) -> Result<JudgeOutcome, ResearchError> {
    let passage_map: HashMap<String, PassageRecord> = passages
        .iter()
        .cloned()
        .map(|record| (record.passage_id.as_str().to_owned(), record))
        .collect();
    let source_map: HashMap<String, SourceRecord> = sources
        .iter()
        .cloned()
        .map(|record| (record.canonical_locator.clone(), record))
        .collect();
    let mut passage_texts = HashMap::new();
    for record in passages {
        if let Ok(text) = read_passage_text(workspace_root, record) {
            passage_texts.insert(record.passage_id.as_str().to_owned(), text);
        }
    }

    let mut structural = check_structure(structured, &passage_map, &passage_texts, &source_map);
    if structural.pending_judge.is_empty() {
        let report = VerificationReport {
            pass_number,
            claims: structural.claims,
            attribution_note: ATTRIBUTION_NOTE.to_owned(),
        };
        store.record_verifications(&report).await?;
        return Ok(JudgeOutcome {
            report,
            usage: None,
            duration_ms: 0,
            executed_model_call: false,
        });
    }

    let step_key = format!("verify:pass:{pass_number}");
    if let Some(existing) = store.step(&step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
        && let Ok(cached) = serde_json::from_str::<VerificationReport>(payload)
    {
        return Ok(JudgeOutcome {
            report: cached,
            usage: None,
            duration_ms: 0,
            executed_model_call: false,
        });
    }

    let request = build_judge_request(model, &structural.pending_judge);
    let started = std::time::Instant::now();
    let response = provider.complete(&request).await?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let raw_text = response.text.as_deref().unwrap_or_default();
    let (tokens_spent, tokens_estimated) =
        charge_tokens(&request, response.text.as_deref(), response.usage);
    let verdicts = parse_judge_reply(raw_text)?;
    let verdict_map: HashMap<usize, (CitationVerdictKind, String)> = verdicts
        .into_iter()
        .map(|(idx, verdict, rationale)| (idx, (verdict, rationale)))
        .collect();

    for pending in &structural.pending_judge {
        if let Some(claim) = structural.claims.get_mut(pending.claim_index) {
            match verdict_map.get(&pending.claim_index) {
                Some((verdict, rationale)) => {
                    claim.verdict = *verdict;
                    claim.rationale = if rationale.trim().is_empty() {
                        match verdict {
                            CitationVerdictKind::Supported => {
                                "supported by retained passage".to_owned()
                            }
                            _ => "passage exists offline, but does not support claim".to_owned(),
                        }
                    } else {
                        rationale.clone()
                    };
                }
                None => {
                    claim.verdict = CitationVerdictKind::UnsupportedAttribution;
                    claim.rationale =
                        "attribution judge omitted a verdict for this claim; failing closed"
                            .to_owned();
                }
            }
        }
    }

    let report = VerificationReport {
        pass_number,
        claims: structural.claims,
        attribution_note: ATTRIBUTION_NOTE.to_owned(),
    };
    let payload = serde_json::to_string(&report).ok();
    store.record_verifications(&report).await?;
    store
        .record_step(&StepRecord {
            step_key,
            phase: "verify".to_owned(),
            round_index: 0,
            state: StepState::Completed,
            tokens_spent,
            tokens_estimated,
            tool_calls: 0,
            result_payload: payload,
            created_at: now,
        })
        .await?;

    Ok(JudgeOutcome {
        report,
        usage: response.usage,
        duration_ms,
        executed_model_call: true,
    })
}
