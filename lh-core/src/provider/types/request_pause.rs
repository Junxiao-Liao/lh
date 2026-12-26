use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestPause {
    pub reason: String,
    pub delay: Duration,
}
