use rust_i18n::t;

use super::strings::MEMORY_SECTION;
use crate::project_memory::MemoryIndex;

pub fn render_memory_section(index: &MemoryIndex) -> String {
    format!("{}\n{}", t!(MEMORY_SECTION), index.text)
}
