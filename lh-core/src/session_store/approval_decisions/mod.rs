mod db;
mod types;

pub(super) use db::{insert, list};
pub use types::{ApprovalDecision, NewApprovalDecision};
