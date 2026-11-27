mod diff;
pub mod file_access;
mod full_reads;
mod kind;
mod reading;
mod revision;
mod strings;
mod text;
mod write_locks;

pub use diff::{line_runs, unified_diff};
pub use file_access::FileAccess;
#[cfg(not(feature = "sandbox"))]
pub use file_access::HostFileAccess;
pub use full_reads::FullReads;
pub use kind::{FileKind, ImageFormat, sniff};
pub use reading::ReadFailure;
pub use revision::revision;
pub use text::{FileText, encode, lines, normalize};
pub use write_locks::PathWriteLocks;
#[cfg(feature = "sandbox")]
pub use reading::MAX_FILE_BYTES;
