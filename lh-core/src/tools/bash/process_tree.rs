use std::{
    io,
    process::{Command, ExitStatus},
};

use process_wrap::std::{ChildWrapper, CommandWrap};

use super::{
    bash_execution::RawExit,
    platform_shell::PlatformShellError,
};

pub fn verify_platform_shell() -> Result<(), PlatformShellError> {
    #[cfg(not(windows))]
    {
        Ok(())
    }
    #[cfg(windows)]
    {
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
                    format!("exit status {}", output.status)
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
}

pub(crate) fn spawn_in_process_tree(builder: Command) -> io::Result<Box<dyn ChildWrapper>> {
    let mut wrapped = CommandWrap::from(builder);
    #[cfg(unix)]
    {
        use process_wrap::std::ProcessGroup;
        wrapped.wrap(ProcessGroup::leader());
    }
    #[cfg(windows)]
    {
        use process_wrap::std::{CreationFlags, JobObject};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
        wrapped.wrap(JobObject);
    }
    wrapped.spawn()
}

pub(crate) fn signaled_exit(status: &ExitStatus) -> RawExit {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        match status.signal() {
            Some(signal) => RawExit::Signaled { signal },
            None => RawExit::Unobserved,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        RawExit::Unobserved
    }
}
