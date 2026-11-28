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

pub use citation_types::{CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification, ReportSection, StructuredReport, VerificationReport};

pub use error::ResearchError;
pub use keys::{ResearchDefaultDepthKey, ResearchEffortKey, ResearchFetchToolsKey, ResearchModelKey, ResearchParallelKey, ResearchSearchToolsKey, config_keys};
pub use listing::list_research_runs;
pub use passage_io::read_retained_passage;

pub use research_tool::ResearchTool;
pub use runner::{ResearchRunRequest, ResearchUsageRecorder, run};

pub use types::{DepthProfile, GapRecord, GapStatus, PassageId, PassageRecord, ResearchLaunch, ResearchListing, ResearchOutcome, ResearchRunId, ResearchRunRecord, RetainedPassage, SourceKind, SourceRecord, SourceStatus};
pub use web_contract::{FetchResponse, SearchHit, SearchResponse};
