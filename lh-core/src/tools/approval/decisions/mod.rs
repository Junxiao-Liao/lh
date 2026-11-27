mod orm;
mod store;
mod types;

pub use store::ApprovalDecisions;
pub use types::NewApprovalDecision;

pub(crate) use orm::register;
