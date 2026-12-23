use crate::deep_research::{
    citation_types::VerificationReport,
    database::DeepResearchDatabase,
    error::DeepResearchError,
    gap_store, run_store, source_passage_store, step_verification_store,
    types::{DeepResearchRunRecord, GapRecord, PassageId, PassageRecord, SourceRecord, StepRecord},
};

#[derive(Clone)]
pub(crate) struct DeepResearchStore {
    database: DeepResearchDatabase,
}

impl DeepResearchStore {
    pub(crate) fn new(database: &DeepResearchDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn create_run(
        &self,
        record: &DeepResearchRunRecord,
    ) -> Result<(), DeepResearchError> {
        run_store::create_run(&self.database, record).await
    }

    pub(crate) async fn run(&self) -> Result<Option<DeepResearchRunRecord>, DeepResearchError> {
        run_store::read_run(&self.database).await
    }

    pub(crate) async fn update_run(
        &self,
        record: &DeepResearchRunRecord,
    ) -> Result<(), DeepResearchError> {
        run_store::update_run(&self.database, record).await
    }

    pub(crate) async fn upsert_gap(&self, gap: &GapRecord) -> Result<(), DeepResearchError> {
        gap_store::upsert_gap(&self.database, gap).await
    }

    pub(crate) async fn gaps(&self) -> Result<Vec<GapRecord>, DeepResearchError> {
        gap_store::list_gaps(&self.database).await
    }

    pub(crate) async fn source(
        &self,
        canonical_locator: &str,
    ) -> Result<Option<SourceRecord>, DeepResearchError> {
        source_passage_store::read_source(&self.database, canonical_locator).await
    }

    pub(crate) async fn sources(&self) -> Result<Vec<SourceRecord>, DeepResearchError> {
        source_passage_store::list_sources(&self.database).await
    }

    pub(crate) async fn upsert_source(
        &self,
        source: &SourceRecord,
    ) -> Result<(), DeepResearchError> {
        source_passage_store::upsert_source(&self.database, source).await
    }

    pub(crate) async fn record_passage(
        &self,
        passage: &PassageRecord,
    ) -> Result<bool, DeepResearchError> {
        source_passage_store::record_passage(&self.database, passage).await
    }

    pub(crate) async fn passage(
        &self,
        passage_id: &PassageId,
    ) -> Result<Option<PassageRecord>, DeepResearchError> {
        source_passage_store::read_passage(&self.database, passage_id).await
    }

    pub(crate) async fn passages(&self) -> Result<Vec<PassageRecord>, DeepResearchError> {
        source_passage_store::list_passages(&self.database).await
    }

    pub(crate) async fn step(
        &self,
        step_key: &str,
    ) -> Result<Option<StepRecord>, DeepResearchError> {
        step_verification_store::read_step(&self.database, step_key).await
    }

    pub(crate) async fn steps(&self) -> Result<Vec<StepRecord>, DeepResearchError> {
        step_verification_store::list_steps(&self.database).await
    }

    pub(crate) async fn record_step(&self, step: &StepRecord) -> Result<(), DeepResearchError> {
        step_verification_store::record_step(&self.database, step).await
    }

    pub(crate) async fn record_verifications(
        &self,
        report: &VerificationReport,
    ) -> Result<(), DeepResearchError> {
        step_verification_store::record_verifications(&self.database, report).await
    }

    pub(crate) async fn latest_verification(
        &self,
    ) -> Result<Option<VerificationReport>, DeepResearchError> {
        step_verification_store::latest_verification(&self.database).await
    }
}
