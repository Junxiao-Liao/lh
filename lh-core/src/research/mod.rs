mod budget;
mod citation_check;
mod citation_judge;
mod citation_types;
mod database;
mod error;
mod gatherer;
mod keys;
mod listing;
mod orm;
mod passage_io;
mod passage_plan;
mod prompt_build;
mod report_render;
mod research_tool;
mod response_parse;
mod runner;
mod store;
mod strings;
mod types;
mod web_contract;

pub use budget::{BudgetSnapshot, charge_tokens};
pub use citation_check::{ATTRIBUTION_NOTE, PendingAttributionCheck, check_structure};
pub use citation_types::{
    CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification, ReportSection,
    StructuredReport, VerificationReport,
};
pub use database::{
    ResearchDatabase, generate_run_id, open_existing_research_database, open_research_database,
    research_models,
};
pub use error::ResearchError;
pub use keys::{
    ResearchDefaultDepthKey, ResearchFetchToolsKey, ResearchModelKey, ResearchParallelKey,
    ResearchSearchToolsKey, config_keys,
};
pub use listing::list_research_runs;
pub use passage_io::{read_passage_text, read_retained_passage, write_passage_file};
pub use passage_plan::{
    PlannedPassage, canonicalize_url, canonicalize_workspace_locator, derive_passage_id,
    plan_passages,
};
pub use report_render::{ReportRenderContext, render_markdown};
pub use research_tool::ResearchTool;
pub use runner::{ResearchRunRequest, ResearchUsageRecorder, run};
pub use store::ResearchStore;
pub use types::{
    DepthProfile, GapRecord, GapStatus, PassageId, PassageRecord, ResearchDepth, ResearchLaunch,
    ResearchListing, ResearchOutcome, ResearchRunId, ResearchRunRecord, ResearchRunState,
    ResearchSummary, RetainedPassage, SourceKind, SourceRecord, SourceStatus, StepRecord,
    StepState, StopReason,
};
pub use web_contract::{
    FetchResponse, ReadExtraction, SearchHit, SearchResponse, parse_fetch_response,
    parse_search_response,
};
