use std::{error::Error, fmt};

use rust_i18n::t;

use super::super::strings::PWSH_MISSING_GUIDANCE;
#[cfg(windows)]
use super::super::strings::{
    PWSH_PROBE_FAILED, PWSH_UNEXPECTED_VERSION_OUTPUT, PWSH_UNSUPPORTED_VERSION,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlatformShell {
    Bash,
    Pwsh,
}

impl PlatformShell {
    pub(super) fn current() -> Self {
        if cfg!(windows) {
            Self::Pwsh
        } else {
            Self::Bash
        }
    }
}

pub(super) fn shell_invocation(shell: PlatformShell, command: &str) -> (&'static str, Vec<&str>) {
    match shell {
        PlatformShell::Bash => ("bash", vec!["-c", command]),
        PlatformShell::Pwsh => (
            "pwsh",
            vec![
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                command,
            ],
        ),
    }
}

pub(super) fn minimal_environment_keys(shell: PlatformShell) -> &'static [&'static str] {
    match shell {
        PlatformShell::Bash => &["PATH", "HOME", "LANG", "LC_ALL"],
        PlatformShell::Pwsh => &[
            "PATH",
            "PATHEXT",
            "SYSTEMROOT",
            "SystemDrive",
            "WINDIR",
            "COMSPEC",
            "USERPROFILE",
            "HOME",
            "TEMP",
            "TMP",
            "APPDATA",
            "LOCALAPPDATA",
        ],
    }
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PwshProbeResult {
    Found { major_version: u32 },
    Missing,
    Failed { detail: String },
    Unreadable { output: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformShellError {
    message: String,
}

impl PlatformShellError {
    pub fn pwsh_missing() -> Self {
        Self {
            message: t!(PWSH_MISSING_GUIDANCE).to_string(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

pub(super) fn pwsh_missing_error_io() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        PlatformShellError::pwsh_missing().to_string(),
    )
}

impl fmt::Display for PlatformShellError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for PlatformShellError {}

#[cfg(windows)]
pub(super) fn parse_pwsh_major_output(stdout: &str) -> Option<u32> {
    stdout.trim().lines().next()?.trim().parse::<u32>().ok()
}

#[cfg(windows)]
pub(super) fn evaluate_pwsh_probe(probe: PwshProbeResult) -> Result<(), PlatformShellError> {
    match probe {
        PwshProbeResult::Found { major_version } if major_version >= 7 => Ok(()),
        PwshProbeResult::Found { major_version } => Err(PlatformShellError {
            message: t!(PWSH_UNSUPPORTED_VERSION, version = major_version).to_string(),
        }),
        PwshProbeResult::Missing => Err(PlatformShellError::pwsh_missing()),
        PwshProbeResult::Failed { detail } => Err(PlatformShellError {
            message: t!(PWSH_PROBE_FAILED, detail = detail.as_str()).to_string(),
        }),
        PwshProbeResult::Unreadable { output } => Err(PlatformShellError {
            message: t!(
                PWSH_PROBE_FAILED,
                detail = t!(PWSH_UNEXPECTED_VERSION_OUTPUT, output = output.as_str()).to_string()
            )
            .to_string(),
        }),
    }
}

pub(super) fn is_missing_pwsh_spawn(shell: PlatformShell, error: &std::io::Error) -> bool {
    shell == PlatformShell::Pwsh && error.kind() == std::io::ErrorKind::NotFound
}

#[cfg(not(windows))]
pub fn verify_platform_shell() -> Result<(), PlatformShellError> {
    Ok(())
}

#[cfg(windows)]
pub fn verify_platform_shell() -> Result<(), PlatformShellError> {
    use std::process::{Command, Stdio};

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
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PwshProbeResult::Missing,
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
