mod bash_arguments;
pub(crate) mod bash_capture;
mod bash_execution;
pub(crate) mod bash_executor;
mod bash_result;
mod bash_tool;
mod platform_shell;

pub(crate) use bash_capture::CaptureSnapshot;
#[cfg(feature = "sandbox")]
pub(crate) use bash_capture::OutputCapture;
pub(crate) use bash_execution::{CommandEnvironment, RawExit, RawRun};
pub(crate) use bash_execution::{RunCommandSpec, RunProgramSpec, run_command, run_program};
#[cfg(not(feature = "sandbox"))]
pub(crate) use bash_executor::HostBashExecutor;
pub(crate) use bash_executor::{
    BashExecutor, BashRequest, CommandStart, OwnedBashRequest, TaskControl,
};
pub use bash_tool::{BashTool, LongCommands};
pub use platform_shell::{PlatformShellError, verify_platform_shell};
