//! Live session events for the frontend. The vocabulary is plain data and the
//! sink is a capability installed at assembly; tools receive only the narrow
//! progress view. The durable record remains the entry tree.

mod session_event;
mod sink;

pub use session_event::{SessionEvent, ToolOutcome};
pub use sink::{EventSink, NullEventSink, ToolProgress};