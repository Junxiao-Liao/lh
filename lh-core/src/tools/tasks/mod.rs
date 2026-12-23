mod completion;
mod error;
mod foreground;
pub(crate) mod keys;
mod notification;
mod orm;
mod query;
mod registry;
mod scheduler;
mod stall;
mod store;
mod strings;
mod watchdog;

pub use error::BackgroundTaskError;
pub(crate) use foreground::ForegroundStart;
pub(crate) use keys::config_keys;
pub use notification::is_task_notification;
pub use query::TaskQuery;
pub(crate) use registry::TaskRegistry;
pub(crate) use registry::current_timestamp;
pub(crate) use scheduler::{BackgroundStart, TaskStart};
pub use store::TaskRecord;

pub(crate) use orm::register;
