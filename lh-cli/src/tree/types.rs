use lh_core::api::session::{EntryOrdinal, ToolOutcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeFilterMode {
    Default,
    Messages,
    User,
    All,
}

impl TreeFilterMode {
    pub const ALL: [Self; 4] = [Self::Default, Self::Messages, Self::User, Self::All];

    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Messages,
            Self::Messages => Self::User,
            Self::User => Self::All,
            Self::All => Self::Default,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Default => Self::All,
            Self::Messages => Self::Default,
            Self::User => Self::Messages,
            Self::All => Self::User,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Messages => "messages",
            Self::User => "user",
            Self::All => "all",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Default => 0,
            Self::Messages => 1,
            Self::User => 2,
            Self::All => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeRowKind {
    User,
    Assistant,
    Tool,
    Thinking,
    ToolResult,
    SubtaskReport,
    Notice,
    Compaction,
    TurnBoundary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RewindAction {
    EditUser {
        parent: Option<EntryOrdinal>,
        prefill: String,
    },
    RewindTo(EntryOrdinal),
    Unavailable(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub ordinal: EntryOrdinal,
    pub parent: Option<EntryOrdinal>,
    pub kind: TreeRowKind,
    pub summary: String,
    pub preview: String,
    pub full_text: String,
    pub timestamp_ms: i64,
    pub outcome: Option<ToolOutcome>,
    pub rewind: RewindAction,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatTreeRow {
    pub node_index: usize,
    pub indent: usize,
    pub show_connector: bool,
    pub is_last: bool,
    pub gutters: Vec<(usize, bool)>,
    pub on_active_path: bool,
    pub is_active_leaf: bool,
    pub foldable: bool,
    pub folded: bool,
}
