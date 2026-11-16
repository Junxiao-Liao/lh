//! The composer: the multiline editor, the completion menu, bounded file
//! completion and rendering.

mod completion;
mod editor;
mod file_completion;
mod render;

pub use completion::{Menu, MenuKind};
pub use editor::Editor;
pub use file_completion::complete_files;
pub use render::render_editor;