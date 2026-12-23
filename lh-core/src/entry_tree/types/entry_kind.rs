#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum EntryKind {
    UserMessage,
    AssistantMessage,
    AssistantReasoning,
    PartialAssistant,
    ToolCall,
    ToolResult,
    TurnBoundary,
    CompactionSummary,
    SubtaskReport,
}
