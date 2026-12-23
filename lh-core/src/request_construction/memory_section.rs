use crate::project_memory::MemoryIndex;
use crate::prompts::prompt_text;

const MEMORY_SECTION: &str = include_str!("../../prompts/sections/memory.md");

pub(super) fn render_memory_section(index: &MemoryIndex) -> String {
    format!("{}\n{}", prompt_text(MEMORY_SECTION), index.text)
}
