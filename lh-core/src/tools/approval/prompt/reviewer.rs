use rust_i18n::t;
use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

use crate::provider::{RequestPause, RetryPatience};
use crate::tools::approval::{action::Action, grant_key::GrantRecord, verdict::Verdict};

#[derive(Debug)]
pub enum ReviewError {
    RequestFailed(String),
    UnreadableAnswer(String),
}

impl fmt::Display for ReviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestFailed(message) | Self::UnreadableAnswer(message) => {
                write!(formatter, "{message}")
            }
        }
    }
}

impl Error for ReviewError {}

pub struct ReviewRequest<'a> {
    pub action: &'a Action,
    pub working_directory: &'a Path,
    pub grants: &'a [GrantRecord],
    pub recent_paths: &'a [PathBuf],
    pub recent_hosts: &'a [String],
    pub patience: RetryPatience,
    pub on_pause: &'a (dyn Fn(RequestPause) + Send + Sync),
    pub cancel: &'a CancellationToken,
}

#[async_trait::async_trait]
pub trait Reviewer: Send + Sync {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError>;
}

pub struct FailClosedReviewer;

#[async_trait::async_trait]
impl Reviewer for FailClosedReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Err(ReviewError::RequestFailed(
            t!(crate::tools::approval::strings::NO_REVIEWER_CONFIGURED).to_string(),
        ))
    }
}
