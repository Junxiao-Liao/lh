use serde::{Deserialize, Serialize};

use crate::{
    provider::Usage,
    session_events::{ChildAccess, TaskState},
    store::SessionId,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildReport {
    pub child_id: SessionId,
    pub agent: String,
    pub access: ChildAccess,
    pub model: String,
    pub status: TaskState,
    pub usage: Option<Usage>,
}
