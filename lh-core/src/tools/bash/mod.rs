mod bash_arguments;
pub mod bash_capture;
mod bash_execution;
pub mod bash_executor;
mod bash_result;
mod bash_tool;
mod platform_shell;
mod process_tree;

pub use bash_capture::{CaptureSnapshot, OutputCapture};
pub use bash_execution::{
    CommandEnvironment, HostCommand, ProgressFn, RawExit, RawRun, run_command, spawn_command,
};
pub use bash_executor::{
    BashExecutor, BashRequest, CommandStart, HostBashExecutor, OwnedBashRequest, TaskControl,
};
pub use bash_tool::{BashTool, DEFAULT_TIMEOUT_SECONDS};
pub use platform_shell::{
    PlatformShellError, PwshProbeResult, evaluate_pwsh_probe, parse_pwsh_major_output,
};
pub use process_tree::{check_process_alive, verify_platform_shell};