use rust_i18n::t;

use crate::store::{begin_write_tx, failure};

use crate::deep_research::{
    database::DeepResearchDatabase,
    error::DeepResearchError,
    orm::{
        DeepResearchDepthRow, DeepResearchOutlineSectionRow, DeepResearchRunRow,
        DeepResearchRunStateRow, StopReasonRow,
    },
    row_mapping::run_from_row,
    strings::{OPERATION_READ_RUN, OPERATION_WRITE_RUN},
    types::DeepResearchRunRecord,
};

pub(in crate::deep_research) async fn create_run(
    database: &DeepResearchDatabase,
    record: &DeepResearchRunRecord,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
    toasty::create!(DeepResearchRunRow {
        run_id: record.run_id.as_str(),
        question: record.question.as_str(),
        depth: DeepResearchDepthRow::from(record.depth),
        parent_session_id: record
            .parent_session_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        context_brief: record.context_brief.clone(),
        parallel: record.parallel,
        token_budget: record.token_budget as i64,
        reserve_percent: i64::from(record.reserve_percent),
        max_rounds: i64::from(record.max_rounds),
        max_parallel_scouts: record.max_parallel_scouts as i64,
        max_fetches_per_round: record.max_fetches_per_round as i64,
        max_tool_calls: i64::from(record.max_tool_calls),
        max_no_progress: i64::from(record.max_no_progress),
        max_failed_attempts: i64::from(record.max_failed_attempts),
        state: DeepResearchRunStateRow::from(record.state),
        stop_reason: record.stop_reason.map(StopReasonRow::from),
        failure_reason: record.failure_reason.clone(),
        current_round: i64::from(record.current_round),
        consecutive_no_progress: i64::from(record.consecutive_no_progress),
        consecutive_failures: i64::from(record.consecutive_failures),
        report_markdown: record.report_markdown.clone(),
        report_json: record.report_json.clone(),
        created_at_ms: record.created_at,
        updated_at_ms: record.updated_at,
        ended_at_ms: record.ended_at,
    })
    .exec(&mut tx)
    .await
    .map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_RUN).to_string(),
    ))?;
    write_outline_in_tx(&mut tx, database, record.run_id.as_str(), &record.outline).await?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_RUN).to_string(),
    ))?;
    Ok(())
}

pub(in crate::deep_research) async fn read_run(
    database: &DeepResearchDatabase,
) -> Result<Option<DeepResearchRunRecord>, DeepResearchError> {
    let mut db = database.db();
    let run_id = database.run_id().as_str();
    let row = DeepResearchRunRow::filter_by_run_id(run_id)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_RUN).to_string(),
        ))?
        .into_iter()
        .next();
    let Some(row) = row else {
        return Ok(None);
    };
    let mut section_rows = DeepResearchOutlineSectionRow::filter_by_run_id(run_id)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_RUN).to_string(),
        ))?;
    section_rows.sort_by_key(|section| section.position);
    let outline = section_rows
        .into_iter()
        .map(|section| section.heading)
        .collect();
    Ok(Some(run_from_row(row, outline)?))
}

pub(in crate::deep_research) async fn update_run(
    database: &DeepResearchDatabase,
    record: &DeepResearchRunRecord,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
    DeepResearchRunRow::filter_by_run_id(record.run_id.as_str())
        .update()
        .state(DeepResearchRunStateRow::from(record.state))
        .stop_reason(record.stop_reason.map(StopReasonRow::from))
        .failure_reason(record.failure_reason.clone())
        .current_round(i64::from(record.current_round))
        .consecutive_no_progress(i64::from(record.consecutive_no_progress))
        .consecutive_failures(i64::from(record.consecutive_failures))
        .report_markdown(record.report_markdown.clone())
        .report_json(record.report_json.clone())
        .updated_at_ms(record.updated_at)
        .ended_at_ms(record.ended_at)
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
    write_outline_in_tx(&mut tx, database, record.run_id.as_str(), &record.outline).await?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_RUN).to_string(),
    ))?;
    Ok(())
}

async fn write_outline_in_tx(
    tx: &mut toasty::Transaction<'_>,
    database: &DeepResearchDatabase,
    run_id: &str,
    outline: &[String],
) -> Result<(), DeepResearchError> {
    DeepResearchOutlineSectionRow::filter_by_run_id(run_id)
        .delete()
        .exec(tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
    for (position, heading) in outline.iter().enumerate() {
        toasty::create!(DeepResearchOutlineSectionRow {
            run_id,
            position: position as i64,
            heading: heading.as_str(),
        })
        .exec(tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
    }
    Ok(())
}
