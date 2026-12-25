#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerContinuation {
    Close,
    ReturnToOnboarding,
    EnterAutoMode,
}
