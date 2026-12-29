use lh_core::api::{session::TaskState, tools::ToolImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolKindIr {
    Read,
    Edit,
    Search,
    Execute,
    Think,
    Fetch,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolStatusIr {
    Pending,
    InProgress,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlanPriorityIr {
    High,
    Medium,
    Low,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlanStatusIr {
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PlanItemIr {
    pub content: String,
    pub priority: PlanPriorityIr,
    pub status: PlanStatusIr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoticeSeverityIr {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct UsageSnapshot {
    pub used: u64,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ConfigChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ConfigChoiceGroup {
    pub id: String,
    pub name: String,
    pub options: Vec<ConfigChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ConfigChoicesIr {
    Ungrouped(Vec<ConfigChoice>),
    Grouped(Vec<ConfigChoiceGroup>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConfigOptionCategoryIr {
    Mode,
    Model,
    ThoughtLevel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ConfigOptionIr {
    pub id: &'static str,
    pub name: String,
    pub category: ConfigOptionCategoryIr,
    pub current_value: String,
    pub options: ConfigChoicesIr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CommandDescriptor {
    pub name: String,
    pub description: String,
    pub input_hint: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) enum DomainUpdate {
    UserMessage {
        message_id: String,
        text: String,
    },
    AgentMessage {
        message_id: String,
        text: String,
    },
    AgentMessageChunk {
        message_id: String,
        delta: String,
    },
    AgentThoughtChunk {
        message_id: String,
        delta: String,
    },
    ToolCall {
        call_id: String,
        tool_name: String,
        title: String,
        kind: ToolKindIr,
        status: ToolStatusIr,
        raw_input: serde_json::Value,
        terminal_command: Option<String>,
    },
    ToolProgress {
        call_id: String,
        tool_name: String,
        output_tail: String,
    },
    ToolFinished {
        call_id: String,
        tool_name: String,
        status: ToolStatusIr,
        exit_code: Option<i32>,
        bounded_output: Option<String>,
        output_file: Option<String>,
        images: Vec<ToolImage>,
        raw_output: Option<serde_json::Value>,
    },
    Plan {
        entries: Vec<PlanItemIr>,
    },
    Notice {
        severity: NoticeSeverityIr,
        message: String,
    },
    CompactionCompleted {
        id: String,
    },
    SubagentUpdated {
        child_id: String,
        agent: String,
        state: TaskState,
        label: Option<String>,
    },
    Usage(UsageSnapshot),
}
