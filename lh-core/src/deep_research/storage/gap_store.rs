use rust_i18n::t;

use crate::store::{begin_write_tx, failure};

use crate::deep_research::{
    database::DeepResearchDatabase,
    error::DeepResearchError,
    orm::{DeepResearchGapRow, GapStatusRow},
    row_mapping::gap_from_row,
    strings::{OPERATION_READ_GAPS, OPERATION_WRITE_GAP},
    types::GapRecord,
};

pub(in crate::deep_research) async fn upsert_gap(
    database: &DeepResearchDatabase,
    gap: &GapRecord,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_GAP).to_string(),
        ))?;
    DeepResearchGapRow::upsert_by_gap_id(gap.gap_id.as_str())
        .description(gap.description.as_str())
        .priority(i64::from(gap.priority))
        .status(GapStatusRow::from(gap.status))
        .evidence_summary(gap.evidence_summary.clone())
        .created_round(i64::from(gap.created_round))
        .updated_round(i64::from(gap.updated_round))
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_GAP).to_string(),
        ))?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_GAP).to_string(),
    ))?;
    Ok(())
}

pub(in crate::deep_research) async fn list_gaps(
    database: &DeepResearchDatabase,
) -> Result<Vec<GapRecord>, DeepResearchError> {
    let mut db = database.db();
    let rows =
        DeepResearchGapRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<DeepResearchError>(
                database.path(),
                t!(OPERATION_READ_GAPS).to_string(),
            ))?;
    let mut gaps: Vec<GapRecord> = rows.into_iter().map(gap_from_row).collect();
    gaps.sort_by(|left, right| {
        left.priority
            .cmp(&right.priority)
            .then_with(|| left.gap_id.cmp(&right.gap_id))
    });
    Ok(gaps)
}
