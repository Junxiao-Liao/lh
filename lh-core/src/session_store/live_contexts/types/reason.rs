#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum ContextReason {
    Creation,
    Compaction,
}
