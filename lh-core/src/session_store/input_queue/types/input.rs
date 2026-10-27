use crate::session_store::TimestampMs;

use super::{sequence::AdmissionSeq, state::InputState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurableInput {
    pub sequence: AdmissionSeq,
    pub payload: String,
    pub admitted_at: TimestampMs,
    pub state: InputState,
}
