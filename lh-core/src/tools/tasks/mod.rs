mod completion;
mod error;
mod foreground;
pub mod keys;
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
pub use foreground::ForegroundStart;
pub use keys::config_keys;
pub use notification::is_task_notification;
pub use query::TaskQuery;
pub use registry::{TaskRegistry, current_timestamp};
pub use scheduler::{BackgroundStart, TaskStart};
pub use store::TaskRecord;

pub(crate) use orm::register;
