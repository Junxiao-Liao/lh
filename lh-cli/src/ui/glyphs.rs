pub const FOCUS_GUTTER: &str = "▶ ";
pub const EMPTY_GUTTER: &str = "  ";
pub const WAITING_GUTTER: &str = "▷ ";
pub const CRUMB_SEP: &str = " › ";

pub const CALLOUT_BAR: &str = "│ ";
pub const ERROR_GUTTER: &str = "✗ ";
pub const CONTENT_GUTTER: &str = "╎ ";
pub const CONTENT_GUTTER_RIGHT: &str = " ╎";

pub const ON: &str = "✓";
pub const OFF: &str = "○";
pub const CHOSEN: &str = "●";
pub const NOT_CHOSEN: &str = "○";
pub const CHECK_TODO: &str = "[ ]";
pub const CHECK_PROGRESS: &str = "[~]";
pub const CHECK_DONE: &str = "[✓]";
pub const INTERRUPTED: &str = "■";
pub const QUEUED: &str = "…";
pub const BACKGROUND: &str = "↻";
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
pub const SCROLL_TRACK: &str = "│";
pub const SCROLL_THUMB: &str = "┃";
pub const BOX_TOP_LEFT: &str = "╭";
pub const BOX_TOP_RIGHT: &str = "╮";
pub const BOX_BOTTOM_LEFT: &str = "╰";
pub const BOX_BOTTOM_RIGHT: &str = "╯";
pub const BOX_VERTICAL: &str = "│";
pub const BOX_HORIZONTAL: &str = "─";
pub const THICK_TOP_LEFT: &str = "┏";
pub const THICK_TOP_RIGHT: &str = "┓";
pub const THICK_BOTTOM_LEFT: &str = "┗";
pub const THICK_BOTTOM_RIGHT: &str = "┛";
pub const THICK_VERTICAL: &str = "┃";
pub const THICK_HORIZONTAL: &str = "━";

pub const COLLAPSED: &str = "▸ ";
pub const EXPANDED: &str = "▾ ";

pub const OK: &str = "✓";
pub const FAIL: &str = "✗";
pub const WARN: &str = "!";
pub const INFO: &str = "·";
pub const SKIP: &str = "–";
pub const SKIPPED_LINES: &str = "⋯";

pub const HAIRLINE: &str = "─";
pub const ELLIPSIS: &str = "…";

pub const TREE_BRANCH: &str = "├─ ";
pub const TREE_LAST: &str = "└─ ";
pub const TREE_PIPE: &str = "│  ";
pub const TREE_SPACE: &str = "   ";

pub fn spinner(tick: u64) -> &'static str {
    SPINNER_FRAMES
        .get(tick as usize / 2 % SPINNER_FRAMES.len())
        .copied()
        .unwrap_or_default()
}
