mod completion;
mod editor;
mod editor_motion;
mod file_completion;
mod hit_test;
mod input_history;
mod menu_render;
mod paste_chips;
mod render;
pub(crate) mod strings;

pub use completion::{InlineTrigger, Menu, MenuItem, MenuKind, detect_trigger};
pub use editor::Editor;
pub use editor_motion::apply_editing_key;
pub use file_completion::complete_files;
pub use hit_test::{composer_cursor_at, inline_cursor_at};
pub use menu_render::draw_menu;
pub use render::{RenderedComposer, render_editor, visual_line_count};
