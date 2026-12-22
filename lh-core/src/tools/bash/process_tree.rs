use std::{
    io,
    process::{Command, ExitStatus},
};

use process_wrap::std::{ChildWrapper, CommandWrap};

#[cfg(windows)]
use rust_i18n::t;

use super::{bash_execution::RawExit, platform_shell::PlatformShellError};

#[cfg(not(windows))]
pub fn verify_platform_shell() -> Result<(), PlatformShellError> {
    Ok(())
}

#[cfg(windows)]
pub fn verify_platform_shell() -> Result<(), PlatformShellError> {
    use std::process::Stdio;

    use super::platform_shell::{PwshProbeResult, evaluate_pwsh_probe, parse_pwsh_major_output};

    let output = Command::new("pwsh")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$PSVersionTable.PSVersion.Major",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let probe = match output {
        Err(error) if error.kind() == io::ErrorKind::NotFound => PwshProbeResult::Missing,
        Err(error) => PwshProbeResult::Failed {
            detail: error.to_string(),
        },
        Ok(output) if !output.status.success() => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                t!(
                    super::super::strings::EXIT_STATUS,
                    status = output.status.to_string()
                )
                .to_string()
            } else {
                stderr
            };
            PwshProbeResult::Failed { detail }
        }
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            match parse_pwsh_major_output(&stdout) {
                Some(major_version) => PwshProbeResult::Found { major_version },
                None => PwshProbeResult::Unreadable {
                    output: stdout.trim().to_owned(),
                },
            }
        }
    };
    evaluate_pwsh_probe(probe)
}

pub(crate) fn spawn_in_process_tree(builder: Command) -> io::Result<Box<dyn ChildWrapper>> {
    let mut wrapped = CommandWrap::from(builder);
    apply_process_tree_wrappers(&mut wrapped);
    wrapped.spawn()
}

#[cfg(unix)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::std::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::std::{CreationFlags, JobObject};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
    wrapped.wrap(JobObject);
}

#[cfg(unix)]
pub(crate) fn signaled_exit(status: &ExitStatus) -> RawExit {
    use std::os::unix::process::ExitStatusExt;

    match status.signal() {
        Some(signal) => RawExit::Signaled { signal },
        None => RawExit::Unobserved,
    }
}

#[cfg(not(unix))]
pub(crate) fn signaled_exit(_status: &ExitStatus) -> RawExit {
    RawExit::Unobserved
}
