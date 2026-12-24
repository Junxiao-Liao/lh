use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use tokio_util::sync::CancellationToken;

use crate::{provider::Provider, session_events::EventSink, store::TimestampMs};

use crate::deep_research::{
    citation_check::{ATTRIBUTION_NOTE, check_structure},
    citation_types::{CitationVerdictKind, StructuredReport, VerificationReport},
    error::DeepResearchError,
    json_call::{JsonCallContext, complete_json_with_retry},
    passage_io::read_passage_text,
    prompt_build::build_judge_request,
    response_parse::parse_judge_reply,
    runner::DeepResearchUsageRecorder,
    store::DeepResearchStore,
    types::{PassageRecord, SourceRecord, StepRecord, StepState},
};

pub(crate) struct JudgeOutcome {
    pub report: VerificationReport,
}

pub(crate) struct VerifyReportRequest<'a> {
    pub workspace_root: &'a Path,
    pub store: &'a DeepResearchStore,
    pub provider: &'a dyn Provider,
    pub model: &'a str,
    pub thinking: f64,
    pub pass_number: u32,
    pub structured: &'a StructuredReport,
    pub passages: &'a [PassageRecord],
    pub sources: &'a [SourceRecord],
    pub events: &'a Arc<dyn EventSink>,
    pub usage_recorder: Option<&'a Arc<dyn DeepResearchUsageRecorder>>,
    pub interrupt: &'a Arc<AtomicBool>,
    pub cancel: &'a CancellationToken,
    pub now: TimestampMs,
}

pub(crate) async fn verify_report(
    input: VerifyReportRequest<'_>,
) -> Result<JudgeOutcome, DeepResearchError> {
    let VerifyReportRequest {
        workspace_root,
        store,
        provider,
        model,
        thinking,
        pass_number,
        structured,
        passages,
        sources,
        events,
        usage_recorder,
        interrupt,
        cancel,
        now,
    } = input;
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
        return Ok(JudgeOutcome { report });
    }

    let step_key = format!("verify:pass:{pass_number}");
    if let Some(existing) = store.step(&step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
        && let Ok(cached) = serde_json::from_str::<VerificationReport>(payload)
    {
        return Ok(JudgeOutcome { report: cached });
    }

    let request = build_judge_request(model, thinking, &structural.pending_judge);
    let call = complete_json_with_retry(
        &JsonCallContext {
            provider,
            events,
            usage_recorder,
            interrupt,
            cancel,
            now,
        },
        request,
        parse_judge_reply,
    )
    .await?;
    let verdicts = call.parsed;
    apply_judge_verdicts(&mut structural, verdicts);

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
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: payload,
            created_at: now,
        })
        .await?;

    Ok(JudgeOutcome { report })
}

fn apply_judge_verdicts(
    structural: &mut crate::deep_research::citation_check::StructuralCheckOutcome,
    verdicts: Vec<(usize, CitationVerdictKind, String)>,
) {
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
                            _ => "passage is stored, but does not support claim".to_owned(),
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
}
