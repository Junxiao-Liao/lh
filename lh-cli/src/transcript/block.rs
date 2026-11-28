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
        status: ToolStatus,
        duration_ms: u64,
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
    pub fn signature(&self) -> String {
        match self {
            Block::User { text } => format!("u:{text}"),
            Block::Assistant { thinking, text } => format!(
                "a:{}:{text}",
                thinking.as_deref().unwrap_or("")
            ),
            Block::Streaming { thinking, text } => format!("st:{thinking}:{text}"),
            Block::System { text, visibility } => format!("s:{visibility:?}:{text}"),
            Block::Plan { entries } => format!("p:{entries:?}"),
            Block::Tool {
                call_id,
                tool_name,
                operation,
                status,
                duration_ms,
                output,
                output_file,
                live_tail,
                masked,
            } => format!(
                "t:{call_id}:{tool_name}:{operation}:{status:?}:{duration_ms}:{masked}:{}:{}:{}",
                output.as_deref().unwrap_or(""),
                output_file.as_deref().unwrap_or(""),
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
