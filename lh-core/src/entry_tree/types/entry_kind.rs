#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum EntryKind {
    UserMessage,
    AssistantMessage,
    ToolCall,
    ToolResult,
    TurnBoundary,
    CompactionSummary,
    SubtaskReport,
}
