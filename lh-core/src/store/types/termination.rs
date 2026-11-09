use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Termination {
    #[serde(rename = "timed_out")]
    TimedOut { seconds: u64 },
    #[serde(rename = "interrupted")]
    Interrupted,
    #[serde(rename = "signaled")]
    Signaled { signal: i32 },
}
