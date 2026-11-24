//! Live session events for the frontend. The vocabulary is plain data and the
//! sink is a capability installed at assembly; tools receive only the narrow
//! progress view. The durable record remains the entry tree.

mod child;
mod request_kind;
mod research;
mod session_event;
mod sink;
mod task;
mod workflow;

pub use child::{ChildAccess, ChildDisposition, ChildSummary};
pub use request_kind::RequestKind;
pub use research::{ResearchDepth, ResearchRunId, ResearchRunState, ResearchSummary, StopReason};
pub use session_event::{SessionEvent, ToolOutcome};
pub use sink::{EventSink, NullEventSink, ToolProgress};
pub use task::{TaskDisposition, TaskId, TaskState, TaskSummary};
pub use workflow::{WorkflowRunId, WorkflowRunState, WorkflowSummary};