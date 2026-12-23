#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub(crate) enum ContextReason {
    Creation,
    Compaction,
}
