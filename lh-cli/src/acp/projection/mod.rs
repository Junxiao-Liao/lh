mod encode_v1;
mod encode_v2;
mod image_content;
mod sink;

pub(crate) use encode_v1::encode_v1_update;
pub(crate) use encode_v1::v1_tool_kind;
pub(crate) use encode_v2::encode_v2_update;
pub(crate) use encode_v2::v2_tool_kind;
pub(crate) use sink::{DomainEventSink, plan_to_domain, project_entries};

#[derive(Clone, Debug)]
pub(super) struct ReplayOptions {
    pub notices_supported: bool,
    pub compaction_supported: bool,
}
