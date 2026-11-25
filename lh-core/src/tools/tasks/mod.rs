mod completion;
mod error;
pub mod keys;
mod notification;
mod orm;
mod registry;
mod stall;
mod store;
mod strings;
mod watchdog;

pub use error::BackgroundTaskError;
pub use notification::is_task_notification;
pub use registry::{
    BackgroundStart, ForegroundHandle, ForegroundStart, TaskQuery, TaskRegistry, TaskStart,
    current_timestamp,
};
pub use store::{TaskRecord, TaskStore};

pub(crate) use orm::register;