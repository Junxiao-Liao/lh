//! Where a workflow script comes from. User scripts load without an extra
//! prompt; project scripts pass the one-time project trust decision; a
//! model-authored script passes a per-run script approval and is never
//! persisted as a reusable workflow without the user saving it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowOrigin {
    User,
    Project,
    Model,
}

impl WorkflowOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Model => "model",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "model" => Some(Self::Model),
            _ => None,
        }
    }
}