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

    pub(crate) fn plus(self, other: Self) -> Self {
        Self {
            uncached_input: self.uncached_input + other.uncached_input,
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
            output: self.output + other.output,
            reasoning: match (self.reasoning, other.reasoning) {
                (Some(earlier), Some(later)) => Some(earlier + later),
                (earlier, later) => earlier.or(later),
            },
        }
    }
}
