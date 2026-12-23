mod budget;
mod citation_check;
mod citation_judge;
mod citation_types;
mod database;
mod deep_research_tool;
mod error;
mod fetch_action;
mod gap_store;
mod gather_state;
mod json_call;
mod keys;
mod launch;
mod listing;
mod loop_driver;
mod orm;
mod passage_io;
mod passage_plan;
mod prompt_build;
mod read_action;
mod report_render;
mod response_parse;
mod retention;
mod row_mapping;
mod run_store;
mod runner;
mod search_action;
mod source_passage_store;
mod stages;
mod step_verification_store;
mod store;
mod strings;
mod telemetry;
mod types;
mod web_contract;

pub use citation_types::{
    CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification, ReportSection,
    StructuredReport, VerificationReport,
};

pub use error::DeepResearchError;
pub use keys::{
    DeepResearchDefaultDepthKey, DeepResearchEffortKey, DeepResearchFetchToolsKey,
    DeepResearchModelKey, DeepResearchParallelKey, DeepResearchSearchToolsKey,
    DeepResearchToolSelection, config_keys,
};
pub use listing::list_deep_research_runs;
pub use passage_io::read_retained_passage;

pub use deep_research_tool::{DeepResearchTool, DeepResearchToolSpec};
pub use runner::{DeepResearchRunRequest, DeepResearchUsageRecorder, run};

pub use types::{
    DeepResearchLaunch, DeepResearchListing, DeepResearchOutcome, DeepResearchRunId,
    DeepResearchRunRecord, DepthProfile, GapRecord, GapStatus, PassageId, PassageRecord,
    RetainedPassage, SourceKind, SourceRecord, SourceStatus,
};
pub use web_contract::{FetchResponse, SearchHit, SearchResponse};
