mod acquire;
mod error;
mod lock_plan;
mod strings;

pub use acquire::OwnerGuard;
pub use error::LockError;
pub use lock_plan::WriterLock;
