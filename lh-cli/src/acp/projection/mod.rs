mod encode_v1;
mod encode_v2;
mod sink;

pub use encode_v1::{encode_v1_update, v1_tool_kind};
pub use encode_v2::{encode_v2_update, v2_tool_kind};
pub use sink::{DomainEventSink, plan_to_domain, project_entries};

#[derive(Clone, Debug)]
pub struct ReplayOptions {
    pub notices_supported: bool,
    pub compaction_supported: bool,
}
