use super::{
    citation_types::VerificationReport,
    database::ResearchDatabase,
    error::ResearchError,
    gap_store, run_store, source_passage_store, step_verification_store,
    types::{
        GapRecord, PassageId, PassageRecord, ResearchRunRecord, SourceRecord, StepRecord,
    },
};

#[derive(Clone)]
pub struct ResearchStore {
    database: ResearchDatabase,
}

impl ResearchStore {
    pub fn new(database: &ResearchDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn create_run(&self, record: &ResearchRunRecord) -> Result<(), ResearchError> {
        run_store::create_run(&self.database, record).await
    }

    pub async fn run(&self) -> Result<Option<ResearchRunRecord>, ResearchError> {
        run_store::read_run(&self.database).await
    }

    pub async fn update_run(&self, record: &ResearchRunRecord) -> Result<(), ResearchError> {
        run_store::update_run(&self.database, record).await
    }

    pub async fn upsert_gap(&self, gap: &GapRecord) -> Result<(), ResearchError> {
        gap_store::upsert_gap(&self.database, gap).await
    }

    pub async fn gaps(&self) -> Result<Vec<GapRecord>, ResearchError> {
        gap_store::list_gaps(&self.database).await
    }

    pub async fn source(
        &self,
        canonical_locator: &str,
    ) -> Result<Option<SourceRecord>, ResearchError> {
        source_passage_store::read_source(&self.database, canonical_locator).await
    }

    pub async fn sources(&self) -> Result<Vec<SourceRecord>, ResearchError> {
        source_passage_store::list_sources(&self.database).await
    }

    pub async fn upsert_source(&self, source: &SourceRecord) -> Result<(), ResearchError> {
        source_passage_store::upsert_source(&self.database, source).await
    }

    pub async fn record_passage(&self, passage: &PassageRecord) -> Result<bool, ResearchError> {
        source_passage_store::record_passage(&self.database, passage).await
    }

    pub async fn passage(
        &self,
        passage_id: &PassageId,
    ) -> Result<Option<PassageRecord>, ResearchError> {
        source_passage_store::read_passage(&self.database, passage_id).await
    }

    pub async fn passages(&self) -> Result<Vec<PassageRecord>, ResearchError> {
        source_passage_store::list_passages(&self.database).await
    }

    pub async fn step(&self, step_key: &str) -> Result<Option<StepRecord>, ResearchError> {
        step_verification_store::read_step(&self.database, step_key).await
    }

    pub async fn steps(&self) -> Result<Vec<StepRecord>, ResearchError> {
        step_verification_store::list_steps(&self.database).await
    }

    pub async fn record_step(&self, step: &StepRecord) -> Result<(), ResearchError> {
        step_verification_store::record_step(&self.database, step).await
    }

    pub async fn record_verifications(
        &self,
        report: &VerificationReport,
    ) -> Result<(), ResearchError> {
        step_verification_store::record_verifications(&self.database, report).await
    }

    pub async fn latest_verification(&self) -> Result<Option<VerificationReport>, ResearchError> {
        step_verification_store::latest_verification(&self.database).await
    }
}
