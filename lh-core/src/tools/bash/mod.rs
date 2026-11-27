mod bash_arguments;
pub mod bash_capture;
mod bash_execution;
pub mod bash_executor;
mod bash_result;
mod bash_tool;
mod platform_shell;
mod process_tree;

#[cfg(feature = "sandbox")]
pub use bash_capture::OutputCapture;
pub use bash_execution::{CommandEnvironment, RawExit, RawRun, run_command};
pub use bash_executor::{
    BashExecutor, BashRequest, CommandStart, HostBashExecutor, OwnedBashRequest, TaskControl,
};
pub use bash_tool::{BashTool, DEFAULT_TIMEOUT_SECONDS};
pub use platform_shell::PlatformShellError;
pub use process_tree::verify_platform_shell;