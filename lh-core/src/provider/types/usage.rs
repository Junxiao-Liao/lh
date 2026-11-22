/// Normalized request usage. Prompt volume is split into uncached input, cache
/// read and cache write so a provider whose input field already includes cached
/// tokens is not double-counted. Output includes reasoning tokens; the reasoning
/// detail is optional because not every provider reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Usage {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub reasoning: Option<u64>,
}

impl Usage {
    pub fn total_input(self) -> u64 {
        self.uncached_input + self.cache_read + self.cache_write
    }
}
