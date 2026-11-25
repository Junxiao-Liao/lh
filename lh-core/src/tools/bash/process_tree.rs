use std::{
    io,
    process::{Child, Command, ExitStatus},
};

use super::{
    bash_execution::RawExit,
    platform_shell::PlatformShellError,
};

#[cfg(unix)]
pub(crate) use unix_platform::{
    ProcessTree, configure_command, is_process_alive, signaled_exit,
};
#[cfg(windows)]
pub(crate) use windows_platform::{
    ProcessTree, configure_command, is_process_alive, signaled_exit,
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

#[cfg(unix)]
mod unix_platform {
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    use super::*;

    pub(crate) struct ProcessTree {
        pgid: Option<i32>,
    }

    impl ProcessTree {
        pub(crate) fn new() -> io::Result<Self> {
            Ok(Self { pgid: None })
        }

        pub(crate) fn attach(&mut self, child: &Child) -> io::Result<()> {
            self.pgid = Some(child.id() as i32);
            Ok(())
        }

        pub(crate) fn kill(&self, _child: &mut Child) {
            if let Some(pgid) = self.pgid {
                unsafe {
                    libc::killpg(pgid, libc::SIGKILL);
                }
            }
        }
    }

    pub(crate) fn configure_command(builder: &mut Command) {
        builder.process_group(0);
    }

    pub(crate) fn signaled_exit(status: &ExitStatus) -> RawExit {
        match status.signal() {
            Some(signal) => RawExit::Signaled { signal },
            None => RawExit::Unobserved,
        }
    }

    #[cfg(target_os = "linux")]
    fn is_zombie(pid: u32) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(end) = stat.rfind(')') else {
            return false;
        };
        stat[end + 1..]
            .trim_start()
            .chars()
            .next()
            .is_some_and(|state| matches!(state, 'Z' | 'X'))
    }

    pub(crate) fn is_process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let alive = unsafe { libc::kill(pid as i32, 0) == 0 };
        #[cfg(target_os = "linux")]
        if alive && is_zombie(pid) {
            return false;
        }
        alive
    }
}

#[cfg(windows)]
mod windows_platform {
    use std::os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    };

    use windows_sys::Win32::{
        Foundation::{HANDLE, WAIT_TIMEOUT},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenProcess, PROCESS_SYNCHRONIZE,
                WaitForSingleObject,
            },
        },
    };

    use super::*;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(process_handle: HANDLE) -> i32;
    }

    pub(crate) struct ProcessTree {
        job: OwnedHandle,
    }

    impl ProcessTree {
        pub(crate) fn new() -> io::Result<Self> {
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = unsafe { OwnedHandle::from_raw_handle(handle) };
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if configured == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { job })
        }

        pub(crate) fn attach(&mut self, child: &Child) -> io::Result<()> {
            let process = child.as_raw_handle();
            if unsafe { AssignProcessToJobObject(self.job.as_raw_handle(), process) } == 0 {
                let error = io::Error::last_os_error();
                let _ = unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
                return Err(error);
            }
            let status = unsafe { NtResumeProcess(process) };
            if status < 0 {
                let _ = unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
                return Err(io::Error::other(format!(
                    "failed to resume child process: NTSTATUS {status:#x}"
                )));
            }
            Ok(())
        }

        pub(crate) fn kill(&self, child: &mut Child) {
            if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
                let _ = child.kill();
            }
        }
    }

    pub(crate) fn configure_command(builder: &mut Command) {
        builder.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }

    pub(crate) fn signaled_exit(_: &ExitStatus) -> RawExit {
        RawExit::Unobserved
    }

    pub(crate) fn is_process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let owned = unsafe { OwnedHandle::from_raw_handle(handle) };
        unsafe { WaitForSingleObject(owned.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

pub fn check_process_alive(pid: u32) -> bool {
    is_process_alive(pid)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn current_process_reports_alive_and_zero_reports_dead() {
        assert!(is_process_alive(std::process::id()));
        assert!(!is_process_alive(0));
    }

    #[test]
    fn process_tree_initializes_on_the_host_platform() {
        assert!(ProcessTree::new().is_ok());
    }
}
