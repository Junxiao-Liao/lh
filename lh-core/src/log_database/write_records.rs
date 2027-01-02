use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rust_i18n::t;

use crate::{
    diagnostics::{CpuProfileRecord, OperationTotals, SlowOperation},
    store::{DatabaseError, begin_write_tx, checkpoint_wal_truncate, failure, open_log_database},
};

use super::{
    orm::{CpuProfileRow, ErrorRow, HourlyTimingRow, ProgramRunRow, SlowOperationRow, models},
    pending_records::{PendingError, PendingRecords},
    recording::RecordedProgram,
    removal::{make_room, remove_expired_once_a_day, remove_older_cpu_profiles},
    strings::OPERATION_WRITE,
};

const MAX_SUBJECT_CHARS: usize = 128;

pub(super) struct LogDatabase {
    path: PathBuf,
    program: RecordedProgram,
    started_at_ms: i64,
    run_id: Option<i64>,
    expired_removed_on_day: Option<i64>,
}

impl LogDatabase {
    pub(super) fn new(path: PathBuf, program: RecordedProgram) -> Self {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .saturating_sub(program.started.elapsed());
        Self {
            path,
            program,
            started_at_ms: stored_millis(since_epoch),
            run_id: None,
            expired_removed_on_day: None,
        }
    }

    pub(super) fn has_written(&self) -> bool {
        self.run_id.is_some()
    }

    pub(super) async fn write(
        &mut self,
        pending: &PendingRecords,
        now_ms: i64,
        ended_at_ms: Option<i64>,
    ) -> Result<Option<i64>, DatabaseError> {
        let mut db = open_log_database(&self.path, models()).await?;
        let failed = || failure::<DatabaseError>(&self.path, t!(OPERATION_WRITE));
        let mut tx = begin_write_tx(&mut db).await.map_err(failed())?;
        make_room(&mut tx).await.map_err(failed())?;
        let cleaned_day = remove_expired_once_a_day(&mut tx, now_ms, self.expired_removed_on_day)
            .await
            .map_err(failed())?;
        let run_id = self.write_run(&mut tx, pending, ended_at_ms).await;
        let run_id = run_id.map_err(failed())?;
        write_rows(&mut tx, run_id, pending)
            .await
            .map_err(failed())?;
        let cpu_profile_id = match &pending.cpu_profile {
            Some(profile) => Some(
                write_cpu_profile(&mut tx, run_id, profile)
                    .await
                    .map_err(failed())?,
            ),
            None => None,
        };
        tx.commit().await.map_err(failed())?;
        self.run_id = Some(run_id);
        self.expired_removed_on_day = Some(cleaned_day);
        if ended_at_ms.is_none() {
            checkpoint_wal_truncate(&mut db).await;
        }
        Ok(cpu_profile_id)
    }

    async fn write_run(
        &self,
        tx: &mut toasty::Transaction<'_>,
        pending: &PendingRecords,
        ended_at_ms: Option<i64>,
    ) -> toasty::Result<i64> {
        let process_id = i64::from(std::process::id());
        let dropped = stored(pending.dropped);
        let stored_run = match self.run_id {
            Some(run_id) => ProgramRunRow::filter_by_id(run_id)
                .exec(tx)
                .await?
                .into_iter()
                .find(|run| {
                    run.process_id == process_id && run.started_at_ms == self.started_at_ms
                }),
            None => None,
        };
        if let Some(run) = stored_run {
            if dropped > 0 || ended_at_ms.is_some() {
                ProgramRunRow::filter_by_id(run.id)
                    .update()
                    .dropped_records(run.dropped_records.saturating_add(dropped))
                    .ended_at_ms(ended_at_ms)
                    .exec(tx)
                    .await?;
            }
            return Ok(run.id);
        }
        let run = toasty::create!(ProgramRunRow {
            program: self.program.program,
            version: self.program.version,
            platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            process_id: process_id,
            started_at_ms: self.started_at_ms,
            ended_at_ms: ended_at_ms,
            dropped_records: dropped,
        })
        .exec(tx)
        .await?;
        Ok(run.id)
    }
}

async fn write_rows(
    tx: &mut toasty::Transaction<'_>,
    run_id: i64,
    pending: &PendingRecords,
) -> toasty::Result<()> {
    for error in &pending.errors {
        write_error(tx, run_id, error).await?;
    }
    for ((hour_start_ms, operation), totals) in &pending.timings {
        write_timing(tx, run_id, *hour_start_ms, operation, *totals).await?;
    }
    for operation in &pending.slow_operations {
        write_slow_operation(tx, run_id, operation).await?;
    }
    Ok(())
}

async fn write_error(
    tx: &mut toasty::Transaction<'_>,
    run_id: i64,
    error: &PendingError,
) -> toasty::Result<()> {
    let PendingError {
        record,
        last_at_ms,
        times,
    } = error;
    let known = ErrorRow::filter_by_run_id(run_id)
        .filter(ErrorRow::fields().message().eq(record.message.clone()))
        .exec(tx)
        .await?
        .into_iter()
        .find(|row| {
            row.component == record.component
                && row.event == record.event
                && row.session_id == record.session_id
        });
    if let Some(row) = known {
        return ErrorRow::filter_by_id(row.id)
            .update()
            .last_at_ms(*last_at_ms)
            .times(row.times.saturating_add(*times))
            .exec(tx)
            .await;
    }
    toasty::create!(ErrorRow {
        run_id: run_id,
        component: record.component,
        event: record.event,
        message: record.message.clone(),
        session_id: record.session_id.clone(),
        details: record.details_json(),
        first_at_ms: record.occurred_at_ms,
        last_at_ms: *last_at_ms,
        times: *times,
    })
    .exec(tx)
    .await?;
    Ok(())
}

async fn write_timing(
    tx: &mut toasty::Transaction<'_>,
    run_id: i64,
    hour_start_ms: i64,
    operation: &'static str,
    totals: OperationTotals,
) -> toasty::Result<()> {
    let of_this_hour = || {
        HourlyTimingRow::filter_by_run_id_and_hour_start_ms_and_operation(
            run_id,
            hour_start_ms,
            operation,
        )
    };
    let known = of_this_hour().exec(tx).await?.into_iter().next();
    if let Some(row) = known {
        return of_this_hour()
            .update()
            .times(row.times.saturating_add(stored(totals.times)))
            .failures(row.failures.saturating_add(stored(totals.failures)))
            .total_us(row.total_us.saturating_add(stored(totals.total_us)))
            .longest_us(row.longest_us.max(stored(totals.longest_us)))
            .exec(tx)
            .await;
    }
    toasty::create!(HourlyTimingRow {
        run_id: run_id,
        hour_start_ms: hour_start_ms,
        operation: operation,
        times: stored(totals.times),
        failures: stored(totals.failures),
        total_us: stored(totals.total_us),
        longest_us: stored(totals.longest_us),
    })
    .exec(tx)
    .await?;
    Ok(())
}

async fn write_slow_operation(
    tx: &mut toasty::Transaction<'_>,
    run_id: i64,
    slow: &SlowOperation,
) -> toasty::Result<()> {
    let subject: Option<String> = slow
        .subject
        .as_ref()
        .map(|subject| subject.chars().take(MAX_SUBJECT_CHARS).collect());
    toasty::create!(SlowOperationRow {
        run_id: run_id,
        operation: slow.operation.as_str(),
        subject: subject,
        session_id: slow.session_id.clone(),
        started_at_ms: slow.started_at_ms,
        duration_ms: stored_millis(slow.duration),
        failed: slow.failed,
    })
    .exec(tx)
    .await?;
    Ok(())
}

async fn write_cpu_profile(
    tx: &mut toasty::Transaction<'_>,
    run_id: i64,
    profile: &CpuProfileRecord,
) -> toasty::Result<i64> {
    let row = toasty::create!(CpuProfileRow {
        run_id: run_id,
        started_at_ms: profile.started_at_ms,
        duration_ms: stored_millis(profile.duration),
        samples_per_second: profile.samples_per_second,
        samples: stored(profile.samples),
        stacks: profile.stacks.clone(),
    })
    .exec(tx)
    .await?;
    remove_older_cpu_profiles(tx).await?;
    Ok(row.id)
}

fn stored(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn stored_millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}
