use toasty::Model;
use toasty::schema::Model as _;

#[derive(Debug, Model)]
#[table = "program_runs"]
pub(super) struct ProgramRunRow {
    #[key]
    pub(super) id: String,
    pub(super) program: String,
    pub(super) version: String,
    pub(super) platform: String,
    pub(super) process_id: i64,
    pub(super) started_at_ms: i64,
    pub(super) ended_at_ms: Option<i64>,
    pub(super) dropped_records: i64,
}

#[derive(Debug, Model)]
#[table = "errors"]
pub(super) struct ErrorRow {
    #[key]
    #[auto]
    pub(super) id: i64,
    #[index]
    pub(super) run_id: String,
    pub(super) component: String,
    pub(super) event: String,
    pub(super) message: String,
    pub(super) session_id: Option<String>,
    pub(super) details: Option<String>,
    pub(super) first_at_ms: i64,
    pub(super) last_at_ms: i64,
    pub(super) times: i64,
}

#[derive(Debug, Model)]
#[table = "hourly_timings"]
pub(super) struct HourlyTimingRow {
    #[key]
    pub(super) run_id: String,
    #[key]
    pub(super) hour_start_ms: i64,
    #[key]
    pub(super) operation: String,
    pub(super) times: i64,
    pub(super) failures: i64,
    pub(super) total_us: i64,
    pub(super) longest_us: i64,
}

#[derive(Debug, Model)]
#[table = "slow_operations"]
pub(super) struct SlowOperationRow {
    #[key]
    #[auto]
    pub(super) id: i64,
    pub(super) run_id: String,
    pub(super) operation: String,
    pub(super) subject: Option<String>,
    pub(super) session_id: Option<String>,
    pub(super) started_at_ms: i64,
    pub(super) duration_ms: i64,
    pub(super) failed: bool,
}

#[derive(Debug, Model)]
#[table = "cpu_profiles"]
pub(super) struct CpuProfileRow {
    #[key]
    #[auto]
    pub(super) id: i64,
    pub(super) run_id: String,
    pub(super) started_at_ms: i64,
    pub(super) duration_ms: i64,
    pub(super) samples_per_second: i64,
    pub(super) samples: i64,
    pub(super) stacks: String,
}

pub(super) fn models() -> toasty::ModelSet {
    let mut models = toasty::ModelSet::new();
    ProgramRunRow::register(&mut models);
    ErrorRow::register(&mut models);
    HourlyTimingRow::register(&mut models);
    SlowOperationRow::register(&mut models);
    CpuProfileRow::register(&mut models);
    models
}
