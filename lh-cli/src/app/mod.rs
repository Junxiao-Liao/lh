//! The app: state vocabulary, effects, pure transitions and the runtime loop.

pub mod effect;
pub mod run;
pub mod state;
pub mod update;

pub use effect::Effect;
pub use state::{AppState, EngineMessage, Focus, Overlay, SessionState, TurnOutcome};
pub use update::{Event, provider_choices, update};