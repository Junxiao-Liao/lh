use lh_core::api::session::TaskState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKindIr {
    Read,
    Edit,
    Execute,
    Think,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatusIr {
    Pending,
    InProgress,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanPriorityIr {
    High,
    Medium,
    Low,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStatusIr {
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanItemIr {
    pub content: String,
    pub priority: PlanPriorityIr,
    pub status: PlanStatusIr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeSeverityIr {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageSnapshot {
    pub used: u64,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigChoiceGroup {
    pub id: String,
    pub name: String,
    pub options: Vec<ConfigChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigChoicesIr {
    Ungrouped(Vec<ConfigChoice>),
    Grouped(Vec<ConfigChoiceGroup>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigOptionCategoryIr {
    Mode,
    Model,
    ThoughtLevel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOptionIr {
    pub id: &'static str,
    pub name: String,
    pub category: ConfigOptionCategoryIr,
    pub current_value: String,
    pub options: ConfigChoicesIr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDescriptor {
    pub name: String,
    pub description: String,
    pub input_hint: Option<String>,
}

#[derive(Clone, Debug)]
pub enum DomainUpdate {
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
        kind: ToolKindIr,
        status: ToolStatusIr,
        raw_input: Option<serde_json::Value>,
        terminal_command: Option<String>,
    },
    ToolProgress {
        call_id: String,
        output_tail: String,
    },
    ToolFinished {
        call_id: String,
        tool_name: String,
        status: ToolStatusIr,
        bounded_output: Option<String>,
        output_file: Option<String>,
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
