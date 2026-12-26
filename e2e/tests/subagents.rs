#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "subagents/cascade.rs"]
mod cascade;
#[path = "subagents/durable_resume.rs"]
mod durable_resume;
#[path = "subagents/interrupt_isolation.rs"]
mod interrupt_isolation;
#[path = "subagents/parent_view.rs"]
mod parent_view;
#[path = "subagents/spawn_inspect.rs"]
mod spawn_inspect;
#[path = "subagents/task_dock.rs"]
mod task_dock;
#[path = "subagents/workflow_results.rs"]
mod workflow_results;
