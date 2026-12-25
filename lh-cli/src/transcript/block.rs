use lh_core::api::session::{PlanEntry, ToolOutcome};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemVisibility {
    LocalNotSent,
    SentToModel,
    CompactionDivider,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    User {
        text: String,
    },
    Assistant {
        thinking: Option<String>,
        text: String,
    },
    Streaming {
        thinking: String,
        text: String,
    },
    Tool {
        call_id: String,
        tool_name: String,
        operation: String,
        outcome: Option<ToolOutcome>,
        duration_ms: Option<u64>,
        output: Option<String>,
        output_file: Option<String>,
        live_tail: Option<String>,
        masked: bool,
    },
    System {
        text: String,
        visibility: SystemVisibility,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
}

impl Block {
    pub fn tool_call_id(&self) -> Option<&str> {
        match self {
            Block::Tool { call_id, .. } => Some(call_id),
            _ => None,
        }
    }
}
