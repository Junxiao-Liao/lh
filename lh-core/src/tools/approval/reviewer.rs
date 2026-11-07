use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
};

use super::{action::Action, grant_key::GrantRecord, verdict::Verdict};

#[derive(Debug)]
pub struct ReviewError {
    message: String,
}

impl ReviewError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ReviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl Error for ReviewError {}

pub struct ReviewRequest<'a> {
    pub action: &'a Action,
    pub working_directory: &'a Path,
    pub grants: &'a [GrantRecord],
    pub recent_paths: &'a [PathBuf],
    pub recent_hosts: &'a [String],
}

#[async_trait::async_trait]
pub trait Reviewer: Send {
    async fn review(&mut self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError>;
}

pub struct FailClosedReviewer;

#[async_trait::async_trait]
impl Reviewer for FailClosedReviewer {
    async fn review(&mut self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Err(ReviewError::new("no reviewer is configured"))
    }
}
