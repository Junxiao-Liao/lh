use super::usage::Usage;

/// A live increment of one streaming model request. `Usage` reports the
/// provider's cumulative counters as they arrive, so a cancelled call still
/// knows what it spent.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelStreamEvent {
    TextDelta(String),
    Usage(Usage),
}