#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum EntryKind {
    UserMessage,
    AssistantMessage,
    AssistantReasoning,
    ToolCall,
    ToolResult,
    TurnBoundary,
    CompactionSummary,
    SubtaskReport,
}
