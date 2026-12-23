mod diff;
pub(crate) mod file_access;
mod full_reads;
mod kind;
mod reading;
mod revision;
mod strings;
mod text;
mod write_locks;

pub(crate) use diff::{line_runs, unified_diff};
pub(crate) use file_access::{FileAccess, FileStat, HostFileAccess};
pub(crate) use full_reads::FullReads;
pub(crate) use kind::{FileKind, ImageFormat, sniff};
pub(crate) use reading::ReadFailure;
pub(crate) use revision::revision;
pub(crate) use text::{FileText, encode, lines, normalize};
pub(crate) use write_locks::PathWriteLocks;
