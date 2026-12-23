mod budget;
mod error;
mod execution;
mod keys;
mod listing;
mod planning;
mod stages;
mod storage;
mod strings;
mod synthesis;
mod tool;
mod types;
mod web_contract;

pub(in crate::deep_research) use execution::{fetch_action, gather_state, loop_driver, passage_io, passage_plan, read_action, retention, runner, search_action, telemetry};
pub(in crate::deep_research) use planning::{json_call, prompt_build, response_parse};
pub(in crate::deep_research) use storage::{database, gap_store, orm, row_mapping, run_store, source_passage_store, step_verification_store, store};
pub(in crate::deep_research) use synthesis::{citation_check, citation_judge, citation_types, report_render};
pub(in crate::deep_research) use tool::{deep_research_tool, launch};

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
