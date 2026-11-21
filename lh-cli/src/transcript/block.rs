//! The transcript block vocabulary. A tool run is one block that updates in
//! place from running to finished, and the plan checklist is one block that
//! updates in place as entries change; everything else is an immutable record.

use lh_core::PlanEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Background,
    Completed,
    Failed,
    Rejected,
    Interrupted,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    Tool {
        call_id: String,
        tool_name: String,
        operation: String,
        status: ToolStatus,
        duration_ms: u64,
        output: Option<String>,
        output_file: Option<String>,
        live_tail: Option<String>,
        expanded: bool,
    },
    System {
        text: String,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
}

impl Block {
    /// A stable signature for render caching: completed blocks keep their
    /// signature, so their layout is computed once per width.
    pub fn signature(&self) -> String {
        match self {
            Block::User { text } => format!("u:{text}"),
            Block::Assistant { text } => format!("a:{text}"),
            Block::System { text } => format!("s:{text}"),
            Block::Plan { entries } => format!("p:{entries:?}"),
            Block::Tool {
                call_id,
                status,
                duration_ms,
                output,
                live_tail,
                expanded,
                ..
            } => format!(
                "t:{call_id}:{status:?}:{duration_ms}:{expanded}:{}:{}",
                output.as_deref().unwrap_or(""),
                live_tail.as_deref().unwrap_or("")
            ),
        }
    }

    pub fn tool_call_id(&self) -> Option<&str> {
        match self {
            Block::Tool { call_id, .. } => Some(call_id),
            _ => None,
        }
    }
}