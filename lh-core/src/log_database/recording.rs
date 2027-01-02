use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Sender, channel},
    thread::Builder,
    time::{Duration, Instant as StartInstant},
};

use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, sleep_until},
};

use crate::{
    diagnostics::{QueuedRecord, mark_program_start, open_record_queue},
    project_state::user_state_roots,
};

use super::{
    pending_records::PendingRecords, write_records::LogDatabase, write_schedule::WriteSchedule,
};

const THREAD_NAME: &str = "log-database";
const LONGEST_WAIT_AT_EXIT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug)]
pub struct RecordedProgram {
    pub program: &'static str,
    pub version: &'static str,
    pub started: StartInstant,
}

pub struct LogRecording {
    stop: oneshot::Sender<Sender<()>>,
}

pub fn start_log_recording(program: RecordedProgram, home: &Path) -> Option<LogRecording> {
    let records = open_record_queue()?;
    mark_program_start(program.started);
    let (stop, stopped) = oneshot::channel();
    let path = user_state_roots(home).log_database();
    Builder::new()
        .name(THREAD_NAME.to_owned())
        .spawn(move || record_until_stopped(path, program, records, stopped))
        .ok()?;
    Some(LogRecording { stop })
}

impl LogRecording {
    pub fn finish(self) {
        let (done, written) = channel();
        if self.stop.send(done).is_ok() {
            let _ = written.recv_timeout(LONGEST_WAIT_AT_EXIT);
        }
    }
}

fn record_until_stopped(
    path: PathBuf,
    program: RecordedProgram,
    records: mpsc::Receiver<QueuedRecord>,
    stopped: oneshot::Receiver<Sender<()>>,
) {
    let database = LogDatabase::new(path, program);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build();
    if let Ok(runtime) = runtime {
        runtime.block_on(Recorder::new(database).run(records, stopped));
    }
}

struct Recorder {
    database: LogDatabase,
    pending: PendingRecords,
    schedule: WriteSchedule,
}

impl Recorder {
    fn new(database: LogDatabase) -> Self {
        Self {
            database,
            pending: PendingRecords::default(),
            schedule: WriteSchedule::starting_at(Instant::now()),
        }
    }

    async fn run(
        mut self,
        mut records: mpsc::Receiver<QueuedRecord>,
        mut stopped: oneshot::Receiver<Sender<()>>,
    ) {
        loop {
            tokio::select! {
                biased;
                done = &mut stopped => {
                    while let Ok(record) = records.try_recv() {
                        self.pending.add(record);
                    }
                    self.write_last().await;
                    if let Ok(done) = done {
                        let _ = done.send(());
                    }
                    return;
                }
                () = sleep_until(self.schedule.next_write()) => self.write_when_new().await,
                Some(record) = records.recv() => self.receive(record),
            }
        }
    }

    fn receive(&mut self, record: QueuedRecord) {
        match record {
            QueuedRecord::Error(_) => self.schedule.error_arrived(Instant::now()),
            QueuedRecord::CpuProfile(_) => self.schedule.write_now(Instant::now()),
            QueuedRecord::SlowOperation(_) => {}
        }
        self.pending.add(record);
    }

    async fn write_when_new(&mut self) {
        self.pending.collect_counters(now_ms());
        self.pending.forget_abandoned_cpu_profile();
        if self.pending.is_empty() {
            self.schedule.succeeded(Instant::now());
            return;
        }
        let written = self.database.write(&self.pending, now_ms(), None).await;
        match written {
            Ok(cpu_profile_id) => {
                self.forget_written(cpu_profile_id);
                self.schedule.succeeded(Instant::now());
            }
            Err(_) => self
                .schedule
                .failed(Instant::now(), self.pending.is_urgent()),
        }
    }

    fn forget_written(&mut self, cpu_profile_id: Option<i64>) {
        let written = std::mem::take(&mut self.pending);
        if let (Some(profile), Some(id)) = (written.cpu_profile, cpu_profile_id) {
            let _ = profile.saved_as.send(id);
        }
    }

    async fn write_last(&mut self) {
        let ended_at_ms = now_ms();
        self.pending.collect_counters(ended_at_ms);
        if !self.pending.is_empty() || self.database.has_written() {
            let _ = self
                .database
                .write(&self.pending, ended_at_ms, Some(ended_at_ms))
                .await;
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
