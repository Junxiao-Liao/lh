//! Background shells, the monitor variant and the stall watchdog. The bash
//! tool's run dispositions detach a command from the turn's blocking wait;
//! this feature owns the live registry, the durable task records, the cap and
//! queue, the completion notifications and the advisory stall notices. The
//! task vocabulary lives with the live events; the execution seams live with
//! the bash tool and the sandbox.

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