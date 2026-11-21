//! Live session events for the frontend. The vocabulary is plain data and the
//! sink is a capability installed at assembly; tools receive only the narrow
//! progress view. The durable record remains the entry tree.

mod request_kind;
mod session_event;
mod sink;
mod task;

pub use request_kind::RequestKind;
pub use session_event::{SessionEvent, ToolOutcome};
pub use sink::{EventSink, NullEventSink, ToolProgress};
pub use task::{TaskDisposition, TaskId, TaskState, TaskSummary};