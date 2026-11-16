//! Notifications: the opt-in policy, the bell/OSC emitter and the config key.

mod config_key;
mod notifier;
mod policy;
pub mod strings;

pub use config_key::NotificationsEnabledKey;
pub use notifier::emit;
pub use policy::{MIN_INTERVAL_MS, NoticeKind, should_notify};