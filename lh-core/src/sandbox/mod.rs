//! The bundled-release microVM sandbox: agent commands and file operations run
//! in a per-session guest while the engine, provider calls, approvals and
//! records stay on the host. The slim release has no VM. The backend is the
//! microsandbox SDK; this feature owns the settings, mount plan, egress review,
//! supervisor and the guest implementations of the tools' execution seams.

mod access_grants;
mod egress_hosts;
mod error;
mod exec_mapping;
mod guest_boot;
mod guest_exec;
mod guest_files;
pub mod keys;
mod mount_plan;
mod runtime;
mod session_sandbox;
mod settings;
mod strings;

pub use access_grants::AccessGrants;
pub use guest_exec::GuestBashExecutor;
pub use guest_files::GuestFileAccess;
pub use session_sandbox::SessionSandbox;
pub use settings::AccessRange;