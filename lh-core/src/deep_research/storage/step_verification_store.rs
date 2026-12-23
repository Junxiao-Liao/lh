use std::collections::HashMap;

use rust_i18n::t;

use crate::store::{begin_write_tx, failure};

use crate::deep_research::{
    citation_check::ATTRIBUTION_NOTE,
    citation_types::{ClaimVerification, VerificationReport},
    database::DeepResearchDatabase,
    error::DeepResearchError,
    orm::{
        CitationVerdictRow, DeepResearchStepRow, DeepResearchVerificationCitationRow,
        DeepResearchVerificationRow, StepStateRow,
    },
    row_mapping::step_from_row,
    strings::{
        OPERATION_READ_STEPS, OPERATION_READ_VERIFICATIONS, OPERATION_WRITE_STEP,
        OPERATION_WRITE_VERIFICATION,
    },
    types::StepRecord,
};

pub(in crate::deep_research) async fn read_step(
    database: &DeepResearchDatabase,
    step_key: &str,
) -> Result<Option<StepRecord>, DeepResearchError> {
    let mut db = database.db();
    let row = DeepResearchStepRow::filter_by_step_key(step_key)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_STEPS).to_string(),
        ))?
        .into_iter()
        .next();
    Ok(row.map(step_from_row))
}

pub(in crate::deep_research) async fn list_steps(
    database: &DeepResearchDatabase,
) -> Result<Vec<StepRecord>, DeepResearchError> {
    let mut db = database.db();
    let rows = DeepResearchStepRow::all()
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_STEPS).to_string(),
        ))?;
    Ok(rows.into_iter().map(step_from_row).collect())
}

pub(in crate::deep_research) async fn record_step(
    database: &DeepResearchDatabase,
    step: &StepRecord,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_STEP).to_string(),
        ))?;
    DeepResearchStepRow::upsert_by_step_key(step.step_key.as_str())
        .phase(step.phase.as_str())
        .round_index(i64::from(step.round_index))
        .state(StepStateRow::from(step.state))
        .tokens_spent(step.tokens_spent as i64)
        .tokens_estimated(step.tokens_estimated)
        .tool_calls(i64::from(step.tool_calls))
        .result_payload(step.result_payload.clone())
        .created_at_ms(step.created_at)
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_STEP).to_string(),
        ))?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_STEP).to_string(),
    ))?;
    Ok(())
}

pub(in crate::deep_research) async fn record_verifications(
    database: &DeepResearchDatabase,
    report: &VerificationReport,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_VERIFICATION).to_string(),
        ))?;
    for claim in &report.claims {
        let row = toasty::create!(DeepResearchVerificationRow {
            pass_number: i64::from(report.pass_number),
            section_heading: claim.section_heading.as_str(),
            claim_text: claim.claim_text.as_str(),
            verdict: CitationVerdictRow::from(claim.verdict),
            rationale: claim.rationale.as_str(),
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_VERIFICATION).to_string(),
        ))?;
        for (position, passage_id) in claim.cited_passages.iter().enumerate() {
            toasty::create!(DeepResearchVerificationCitationRow {
                claim_seq: row.claim_seq,
                position: position as i64,
                passage_id: passage_id.as_str(),
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<DeepResearchError>(
                database.path(),
                t!(OPERATION_WRITE_VERIFICATION).to_string(),
            ))?;
        }
    }
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_VERIFICATION).to_string(),
    ))?;
    Ok(())
}

pub(in crate::deep_research) async fn latest_verification(
    database: &DeepResearchDatabase,
) -> Result<Option<VerificationReport>, DeepResearchError> {
    let mut db = database.db();
    let latest_row = DeepResearchVerificationRow::all()
        .order_by(DeepResearchVerificationRow::fields().pass_number().desc())
        .limit(1)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_VERIFICATIONS).to_string(),
        ))?
        .into_iter()
        .next();
    let Some(latest_row) = latest_row else {
        return Ok(None);
    };
    let max_pass = latest_row.pass_number;
    let mut matched = DeepResearchVerificationRow::filter_by_pass_number(max_pass)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_VERIFICATIONS).to_string(),
        ))?;
    matched.sort_by_key(|row| row.claim_seq);
    let mut citations_by_claim: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for row in &matched {
        let cites = DeepResearchVerificationCitationRow::filter_by_claim_seq(row.claim_seq)
            .exec(&mut db)
            .await
            .map_err(failure::<DeepResearchError>(
                database.path(),
                t!(OPERATION_READ_VERIFICATIONS).to_string(),
            ))?;
        for cite in cites {
            citations_by_claim
                .entry(cite.claim_seq)
                .or_default()
                .push((cite.position, cite.passage_id));
        }
    }
    let claims = matched
        .into_iter()
        .map(|row| {
            let mut pairs = citations_by_claim
                .remove(&row.claim_seq)
                .unwrap_or_default();
            pairs.sort_by_key(|(pos, _)| *pos);
            let cited_passages = pairs.into_iter().map(|(_, id)| id).collect();
            ClaimVerification {
                section_heading: row.section_heading,
                claim_text: row.claim_text,
                cited_passages,
                verdict: row.verdict.into(),
                rationale: row.rationale,
            }
        })
        .collect();
    Ok(Some(VerificationReport {
        pass_number: max_pass.max(0) as u32,
        claims,
        attribution_note: ATTRIBUTION_NOTE.to_owned(),
    }))
}
