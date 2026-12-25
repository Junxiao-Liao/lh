use rust_i18n::t;

use super::{
    error::SessionError,
    orm::RequestUsageRow,
    strings::{OPERATION_READ_USAGE, OPERATION_RECORD_USAGE},
};
use crate::{
    entry_tree::EntryOrdinal,
    provider::Usage,
    session_events::RequestKind,
    store::{SessionDatabase, TimestampMs, failure},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RequestUsage {
    pub kind: RequestKind,
    pub model: String,
    pub leaf: Option<EntryOrdinal>,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
    pub created_at: TimestampMs,
}

#[derive(Clone, Copy)]
pub(crate) struct UsageRecord<'a> {
    pub kind: RequestKind,
    pub model: &'a str,
    pub leaf: Option<EntryOrdinal>,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
    pub now: TimestampMs,
}

#[derive(Clone)]
pub(crate) struct RequestUsages {
    database: SessionDatabase,
}

impl RequestUsages {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn record(&self, record: UsageRecord<'_>) -> Result<(), SessionError> {
        let UsageRecord {
            kind,
            model,
            leaf,
            usage,
            duration_ms,
            now,
        } = record;
        let mut db = self.database.db();
        let tokens = usage.map(|usage| Tokens {
            uncached_input: usage.uncached_input as i64,
            cache_read: usage.cache_read as i64,
            cache_write: usage.cache_write as i64,
            output: usage.output as i64,
            reasoning: usage.reasoning.map(|value| value as i64),
        });
        toasty::create!(RequestUsageRow {
            kind,
            model: model.to_owned(),
            leaf_ordinal: leaf.map(|ordinal| ordinal.0),
            uncached_input: tokens.as_ref().map(|tokens| tokens.uncached_input),
            cache_read: tokens.as_ref().map(|tokens| tokens.cache_read),
            cache_write: tokens.as_ref().map(|tokens| tokens.cache_write),
            output: tokens.as_ref().map(|tokens| tokens.output),
            reasoning: tokens.as_ref().and_then(|tokens| tokens.reasoning),
            duration_ms: duration_ms as i64,
            created_at_ms: now,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<SessionError>(
            self.database.path(),
            t!(OPERATION_RECORD_USAGE, kind = kind.as_str()).to_string(),
        ))?;
        Ok(())
    }

    pub(crate) async fn all(&self) -> Result<Vec<RequestUsage>, SessionError> {
        let mut db = self.database.db();
        let rows = RequestUsageRow::all()
            .order_by(RequestUsageRow::fields().usage_seq().asc())
            .exec(&mut db)
            .await
            .map_err(failure::<SessionError>(
                self.database.path(),
                t!(OPERATION_READ_USAGE).to_string(),
            ))?;
        Ok(rows.into_iter().map(RequestUsage::from).collect())
    }

    pub(crate) async fn last_turn(&self) -> Result<Option<RequestUsage>, SessionError> {
        let mut db = self.database.db();
        let row = RequestUsageRow::filter(RequestUsageRow::fields().kind().eq(RequestKind::Turn))
            .order_by(RequestUsageRow::fields().usage_seq().desc())
            .limit(1)
            .exec(&mut db)
            .await
            .map_err(failure::<SessionError>(
                self.database.path(),
                t!(OPERATION_READ_USAGE).to_string(),
            ))?
            .into_iter()
            .next();
        Ok(row.map(RequestUsage::from))
    }
}

struct Tokens {
    uncached_input: i64,
    cache_read: i64,
    cache_write: i64,
    output: i64,
    reasoning: Option<i64>,
}

impl From<RequestUsageRow> for RequestUsage {
    fn from(row: RequestUsageRow) -> Self {
        let usage = row.uncached_input.map(|uncached_input| Usage {
            uncached_input: uncached_input.max(0) as u64,
            cache_read: row.cache_read.unwrap_or(0).max(0) as u64,
            cache_write: row.cache_write.unwrap_or(0).max(0) as u64,
            output: row.output.unwrap_or(0).max(0) as u64,
            reasoning: row.reasoning.map(|value| value.max(0) as u64),
        });
        Self {
            kind: row.kind,
            model: row.model,
            leaf: row.leaf_ordinal.map(EntryOrdinal),
            usage,
            duration_ms: row.duration_ms.max(0) as u64,
            created_at: row.created_at_ms,
        }
    }
}
