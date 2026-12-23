use std::collections::HashMap;

use rust_i18n::t;

use crate::store::{begin_write_tx, failure};

use crate::deep_research::{
    database::DeepResearchDatabase,
    error::DeepResearchError,
    orm::{DeepResearchPassageRow, DeepResearchSourceRow, SourceKindRow, SourceStatusRow},
    row_mapping::{passage_from_row, source_from_row},
    strings::{
        OPERATION_READ_PASSAGES, OPERATION_READ_SOURCES, OPERATION_WRITE_PASSAGE,
        OPERATION_WRITE_SOURCE,
    },
    types::{PassageId, PassageRecord, SourceRecord},
};

pub(in crate::deep_research) async fn read_source(
    database: &DeepResearchDatabase,
    canonical_locator: &str,
) -> Result<Option<SourceRecord>, DeepResearchError> {
    let mut db = database.db();
    let row = DeepResearchSourceRow::filter_by_canonical_locator(canonical_locator)
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_SOURCES).to_string(),
        ))?
        .into_iter()
        .next();
    Ok(row.map(source_from_row))
}

pub(in crate::deep_research) async fn list_sources(
    database: &DeepResearchDatabase,
) -> Result<Vec<SourceRecord>, DeepResearchError> {
    let mut db = database.db();
    let rows = DeepResearchSourceRow::all()
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_SOURCES).to_string(),
        ))?;
    Ok(rows.into_iter().map(source_from_row).collect())
}

pub(in crate::deep_research) async fn upsert_source(
    database: &DeepResearchDatabase,
    source: &SourceRecord,
) -> Result<(), DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_SOURCE).to_string(),
        ))?;
    DeepResearchSourceRow::upsert_by_canonical_locator(&source.canonical_locator)
        .raw_locator(source.raw_locator.as_str())
        .source_kind(SourceKindRow::from(source.source_kind))
        .tool_name(source.tool_name.as_str())
        .title(source.title.clone())
        .status(SourceStatusRow::from(source.status))
        .http_status(source.http_status.map(i64::from))
        .revision(source.revision.clone())
        .error_detail(source.error_detail.clone())
        .fetched_at_ms(source.fetched_at)
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_SOURCE).to_string(),
        ))?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_SOURCE).to_string(),
    ))?;
    Ok(())
}

pub(in crate::deep_research) async fn record_passage(
    database: &DeepResearchDatabase,
    passage: &PassageRecord,
) -> Result<bool, DeepResearchError> {
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_PASSAGE).to_string(),
        ))?;
    let existing = DeepResearchPassageRow::filter_by_passage_id(passage.passage_id.as_str())
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_PASSAGES).to_string(),
        ))?;
    if !existing.is_empty() {
        return Ok(false);
    }
    let sources =
        DeepResearchSourceRow::filter_by_canonical_locator(passage.canonical_locator.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<DeepResearchError>(
                database.path(),
                t!(OPERATION_READ_SOURCES).to_string(),
            ))?;
    if sources.is_empty() {
        toasty::create!(DeepResearchSourceRow {
            canonical_locator: passage.canonical_locator.as_str(),
            raw_locator: passage.canonical_locator.as_str(),
            source_kind: SourceKindRow::from(passage.source_kind),
            tool_name: "",
            title: passage.title.clone(),
            status: SourceStatusRow::Fetched,
            http_status: None,
            revision: None,
            error_detail: None,
            fetched_at_ms: passage.created_at,
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_WRITE_SOURCE).to_string(),
        ))?;
    }
    toasty::create!(DeepResearchPassageRow {
        passage_id: passage.passage_id.as_str(),
        canonical_locator: passage.canonical_locator.as_str(),
        excerpt_span: passage.excerpt_span.as_str(),
        byte_len: passage.byte_len as i64,
        file_rel_path: passage.file_rel_path.as_str(),
        created_at_ms: passage.created_at,
    })
    .exec(&mut tx)
    .await
    .map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_PASSAGE).to_string(),
    ))?;
    tx.commit().await.map_err(failure::<DeepResearchError>(
        database.path(),
        t!(OPERATION_WRITE_PASSAGE).to_string(),
    ))?;
    Ok(true)
}

pub(in crate::deep_research) async fn read_passage(
    database: &DeepResearchDatabase,
    passage_id: &PassageId,
) -> Result<Option<PassageRecord>, DeepResearchError> {
    let mut db = database.db();
    let row = DeepResearchPassageRow::filter_by_passage_id(passage_id.as_str())
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_PASSAGES).to_string(),
        ))?
        .into_iter()
        .next();
    let Some(row) = row else {
        return Ok(None);
    };
    let source = read_source(database, &row.canonical_locator).await?;
    Ok(Some(passage_from_row(row, source.as_ref())?))
}

pub(in crate::deep_research) async fn list_passages(
    database: &DeepResearchDatabase,
) -> Result<Vec<PassageRecord>, DeepResearchError> {
    let mut db = database.db();
    let rows = DeepResearchPassageRow::all()
        .exec(&mut db)
        .await
        .map_err(failure::<DeepResearchError>(
            database.path(),
            t!(OPERATION_READ_PASSAGES).to_string(),
        ))?;
    let sources: HashMap<String, SourceRecord> = list_sources(database)
        .await?
        .into_iter()
        .map(|source| (source.canonical_locator.clone(), source))
        .collect();
    let mut passages: Vec<PassageRecord> = rows
        .into_iter()
        .map(|row| {
            let source = sources.get(&row.canonical_locator);
            passage_from_row(row, source)
        })
        .collect::<Result<_, _>>()?;
    passages.sort_by(|left, right| {
        left.created_at
            .0
            .cmp(&right.created_at.0)
            .then_with(|| left.passage_id.as_str().cmp(right.passage_id.as_str()))
    });
    Ok(passages)
}
