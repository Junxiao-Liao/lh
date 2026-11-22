//! The engine bridge: the channel event sink and the per-session runner
//! lifecycle. The frontend owns its turn; core executes it.

mod bridge;
mod event_sink;
mod trust;

pub use bridge::{SessionBridge, now_ms};
pub use event_sink::ChannelEventSink;
pub use trust::InteractiveTrustDecider;
