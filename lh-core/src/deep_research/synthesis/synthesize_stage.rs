use std::sync::atomic::Ordering;

use crate::{
    deep_research::{
        citation_judge::{VerifyReportRequest, verify_report},
        citation_types::{StructuredReport, VerificationReport},
        error::DeepResearchError,
        json_call::{JsonCallContext, complete_json_with_retry},
        planning::plan_stage::StageContext,
        prompt_build::{SynthesizeRequestInput, build_repair_request, build_synthesize_request},
        response_parse::parse_report_reply,
        telemetry::{current_budget, emit_event},
        types::{
            DeepResearchRunRecord, DepthProfile, PassageRecord, RetainedPassage, SourceRecord,
            StepRecord, StepState,
        },
    },
    session_events::StopReason,
};

pub(in crate::deep_research) async fn run_synthesize_step(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    profile: DepthProfile,
    passages: &[RetainedPassage],
    stop_reason: StopReason,
) -> Result<StructuredReport, DeepResearchError> {
    let step_key = "synth:draft";
    if let Some(existing) = stage.store.step(step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return parse_report_reply(payload, "synthesize");
    }
    let model_req = build_synthesize_request(SynthesizeRequestInput {
        model: stage.model,
        thinking: stage.thinking,
        question: &run_record.question,
        context_brief: run_record.context_brief.as_deref(),
        profile,
        outline: &run_record.outline,
        passages,
        stop_reason: stop_reason.as_str(),
    });
    let call = complete_json_with_retry(
        &JsonCallContext {
            provider: stage.provider,
            events: stage.events,
            usage_recorder: stage.usage_recorder,
            interrupt: stage.interrupt,
            cancel: stage.cancel,
            now: stage.now,
        },
        model_req,
        |raw| parse_report_reply(raw, "synthesize"),
    )
    .await?;
    stage
        .store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "synthesize".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(call.parsed)
}

pub(in crate::deep_research) async fn run_verify_and_repair(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    mut report: StructuredReport,
    passages: &[RetainedPassage],
    passage_records: &[PassageRecord],
    sources: &[SourceRecord],
) -> Result<(StructuredReport, VerificationReport), DeepResearchError> {
    emit_event(stage.events, stage.store, run_record, Some("verify"), false).await?;

    let first_judge = verify_report(VerifyReportRequest {
        workspace_root: stage.workspace_root,
        store: stage.store,
        provider: stage.provider,
        model: stage.model,
        thinking: stage.thinking,
        pass_number: 1,
        structured: &report,
        passages: passage_records,
        sources,
        events: stage.events,
        usage_recorder: stage.usage_recorder,
        interrupt: stage.interrupt,
        cancel: stage.cancel,
        now: stage.now,
    })
    .await?;
    let mut verification = first_judge.report;

    if !verification.all_supported() {
        let budget = current_budget(stage.store, run_record).await?;
        if budget.reserve_available() && !stage.interrupt.load(Ordering::Relaxed) {
            emit_event(stage.events, stage.store, run_record, Some("repair"), false).await?;
            let repaired =
                run_repair_step(stage, run_record, &report, &verification, passages).await?;
            if let Some(repaired) = repaired {
                report = repaired;
                let second_judge = verify_report(VerifyReportRequest {
                    workspace_root: stage.workspace_root,
                    store: stage.store,
                    provider: stage.provider,
                    model: stage.model,
                    thinking: stage.thinking,
                    pass_number: 2,
                    structured: &report,
                    passages: passage_records,
                    sources,
                    events: stage.events,
                    usage_recorder: stage.usage_recorder,
                    interrupt: stage.interrupt,
                    cancel: stage.cancel,
                    now: stage.now,
                })
                .await?;
                verification = second_judge.report;
            }
        }
    }

    Ok((report, verification))
}

async fn run_repair_step(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    previous: &StructuredReport,
    verification: &VerificationReport,
    passages: &[RetainedPassage],
) -> Result<Option<StructuredReport>, DeepResearchError> {
    let step_key = "synth:repair:1";
    if let Some(existing) = stage.store.step(step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return Ok(Some(parse_report_reply(payload, "repair")?));
    }
    let rejected = verification.rejected_claims();
    if rejected.is_empty() {
        return Ok(None);
    }
    let model_req = build_repair_request(
        stage.model,
        stage.thinking,
        &run_record.question,
        previous,
        &rejected,
        passages,
    );
    let call = complete_json_with_retry(
        &JsonCallContext {
            provider: stage.provider,
            events: stage.events,
            usage_recorder: stage.usage_recorder,
            interrupt: stage.interrupt,
            cancel: stage.cancel,
            now: stage.now,
        },
        model_req,
        |raw| parse_report_reply(raw, "repair"),
    )
    .await?;
    stage
        .store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "repair".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(Some(call.parsed))
}

