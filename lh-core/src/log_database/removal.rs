use std::collections::{BTreeMap, BTreeSet};

use toasty::stmt::in_list;

use crate::store::{value_as_i64, value_as_string};

use super::orm::ProgramRunRow;

const DAY_MS: i64 = 86_400_000;
const KEPT_DAYS: i64 = 30;
const ROWS_REMOVED_AT_ONCE: usize = 2000;
const KEPT_CPU_PROFILES: usize = 10;
const RUNS_REMOVED_AT_ONCE: usize = 500;

const DATED_TABLES: [(&str, &str); 4] = [
    ("errors", "last_at_ms"),
    ("hourly_timings", "hour_start_ms"),
    ("slow_operations", "started_at_ms"),
    ("cpu_profiles", "started_at_ms"),
];

#[derive(Clone, Copy)]
struct StoredRow {
    at_ms: i64,
    table: &'static str,
    row_id: i64,
}

pub(super) async fn make_room(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    let most_pages = pragma(tx, "max_page_count").await?;
    if used_pages(tx).await? <= most_pages / 10 * 9 {
        return Ok(());
    }
    while used_pages(tx).await? > most_pages / 4 * 3 {
        let oldest = oldest_rows(tx).await?;
        if oldest.is_empty() {
            break;
        }
        for (table, last_row_id) in last_row_of_each_table(&oldest) {
            execute(
                tx,
                &format!("DELETE FROM {table} WHERE rowid <= {last_row_id}"),
            )
            .await?;
        }
    }
    remove_runs_without_rows(tx).await
}

pub(super) async fn remove_expired_once_a_day(
    tx: &mut toasty::Transaction<'_>,
    now_ms: i64,
    removed_on_day: Option<i64>,
) -> toasty::Result<i64> {
    let today = now_ms.div_euclid(DAY_MS);
    if removed_on_day == Some(today) {
        return Ok(today);
    }
    let newest_run = integer_rows(
        tx,
        "SELECT started_at_ms FROM program_runs ORDER BY started_at_ms DESC LIMIT 1",
    )
    .await?;
    let a_run_of_today_did_it = newest_run
        .first()
        .and_then(|row| row.first())
        .is_some_and(|started_at_ms| started_at_ms.div_euclid(DAY_MS) == today);
    if a_run_of_today_did_it {
        return Ok(today);
    }
    let oldest_kept_ms = now_ms - KEPT_DAYS * DAY_MS;
    for (table, time_column) in DATED_TABLES {
        execute(
            tx,
            &format!("DELETE FROM {table} WHERE {time_column} < {oldest_kept_ms}"),
        )
        .await?;
    }
    remove_runs_without_rows(tx).await?;
    Ok(today)
}

pub(super) async fn remove_older_cpu_profiles(
    tx: &mut toasty::Transaction<'_>,
) -> toasty::Result<()> {
    let newest = integer_rows(tx, "SELECT id FROM cpu_profiles ORDER BY id DESC").await?;
    let Some(newest_removed) = newest.get(KEPT_CPU_PROFILES).and_then(|row| row.first()) else {
        return Ok(());
    };
    execute(
        tx,
        &format!("DELETE FROM cpu_profiles WHERE id <= {newest_removed}"),
    )
    .await
}

async fn oldest_rows(tx: &mut toasty::Transaction<'_>) -> toasty::Result<Vec<StoredRow>> {
    let mut candidates = Vec::new();
    for (table, time_column) in DATED_TABLES {
        let first_rows = integer_rows(
            tx,
            &format!(
                "SELECT rowid, {time_column} FROM {table} ORDER BY rowid LIMIT {ROWS_REMOVED_AT_ONCE}"
            ),
        )
        .await?;
        candidates.extend(first_rows.iter().filter_map(|row| {
            Some(StoredRow {
                row_id: *row.first()?,
                at_ms: *row.get(1)?,
                table,
            })
        }));
    }
    candidates.sort_by_key(|row| row.at_ms);
    candidates.truncate(ROWS_REMOVED_AT_ONCE);
    Ok(candidates)
}

fn last_row_of_each_table(rows: &[StoredRow]) -> BTreeMap<&'static str, i64> {
    rows.iter().fold(BTreeMap::new(), |mut last_rows, row| {
        let last = last_rows.entry(row.table).or_insert(row.row_id);
        *last = (*last).max(row.row_id);
        last_rows
    })
}

async fn remove_runs_without_rows(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    let mut runs_with_rows = BTreeSet::new();
    for (table, _) in DATED_TABLES {
        runs_with_rows
            .extend(first_texts(tx, &format!("SELECT DISTINCT run_id FROM {table}")).await?);
    }
    let without_rows: Vec<String> = first_texts(tx, "SELECT id FROM program_runs")
        .await?
        .into_iter()
        .filter(|run_id| !runs_with_rows.contains(run_id))
        .collect();
    for run_ids in without_rows.chunks(RUNS_REMOVED_AT_ONCE) {
        ProgramRunRow::filter(in_list(ProgramRunRow::fields().id(), run_ids.to_vec()))
            .delete()
            .exec(tx)
            .await?;
    }
    Ok(())
}

async fn used_pages(tx: &mut toasty::Transaction<'_>) -> toasty::Result<i64> {
    Ok(pragma(tx, "page_count").await? - pragma(tx, "freelist_count").await?)
}

async fn pragma(tx: &mut toasty::Transaction<'_>, name: &str) -> toasty::Result<i64> {
    let rows = integer_rows(tx, &format!("PRAGMA {name}")).await?;
    Ok(rows
        .first()
        .and_then(|row| row.first())
        .copied()
        .unwrap_or(0))
}

async fn integer_rows(
    tx: &mut toasty::Transaction<'_>,
    query: &str,
) -> toasty::Result<Vec<Vec<i64>>> {
    let rows = toasty::sql::query(query).exec(tx).await?;
    Ok(rows
        .iter()
        .filter_map(|row| row.as_record())
        .map(|record| record.fields.iter().filter_map(value_as_i64).collect())
        .collect())
}

async fn first_texts(tx: &mut toasty::Transaction<'_>, query: &str) -> toasty::Result<Vec<String>> {
    let rows = toasty::sql::query(query).exec(tx).await?;
    Ok(rows
        .iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.first().and_then(value_as_string))
        .collect())
}

async fn execute(tx: &mut toasty::Transaction<'_>, statement: &str) -> toasty::Result<()> {
    toasty::sql::statement(statement).exec(tx).await?;
    Ok(())
}
