use std::{error::Error, fmt};

use rust_i18n::t;

use super::super::strings::{
    PWSH_MISSING_GUIDANCE, PWSH_PROBE_FAILED, PWSH_UNSUPPORTED_VERSION,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformShell {
    Bash,
    Pwsh,
}

impl PlatformShell {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Pwsh
        } else {
            Self::Bash
        }
    }
}

pub fn shell_invocation(shell: PlatformShell, command: &str) -> (&'static str, Vec<&str>) {
    match shell {
        PlatformShell::Bash => ("bash", vec!["-c", command]),
        PlatformShell::Pwsh => (
            "pwsh",
            vec!["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", command],
        ),
    }
}

pub fn minimal_environment_keys(shell: PlatformShell) -> &'static [&'static str] {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PwshProbeResult {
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

pub fn pwsh_missing_error_io() -> std::io::Error {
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

pub fn parse_pwsh_major_output(stdout: &str) -> Option<u32> {
    stdout.trim().lines().next()?.trim().parse::<u32>().ok()
}

pub fn evaluate_pwsh_probe(probe: PwshProbeResult) -> Result<(), PlatformShellError> {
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
                detail = format!("unexpected version output: {output}")
            )
            .to_string(),
        }),
    }
}

pub fn is_missing_pwsh_spawn(shell: PlatformShell, error: &std::io::Error) -> bool {
    shell == PlatformShell::Pwsh && error.kind() == std::io::ErrorKind::NotFound
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn invocation_matches_the_platform_shell() {
        assert_eq!(
            shell_invocation(PlatformShell::Bash, "echo hi"),
            ("bash", vec!["-c", "echo hi"])
        );
        assert_eq!(
            shell_invocation(PlatformShell::Pwsh, "Write-Output hi"),
            (
                "pwsh",
                vec![
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "Write-Output hi"
                ]
            )
        );
    }

    #[test]
    fn pwsh_probe_accepts_seven_plus_and_explains_missing_or_older() {
        assert!(evaluate_pwsh_probe(PwshProbeResult::Found { major_version: 7 }).is_ok());
        assert!(evaluate_pwsh_probe(PwshProbeResult::Found { major_version: 8 }).is_ok());

        let old = evaluate_pwsh_probe(PwshProbeResult::Found { major_version: 5 }).unwrap_err();
        assert!(old.to_string().contains("PowerShell 5"));
        assert!(old.to_string().contains("PowerShell 7+"));

        let missing = evaluate_pwsh_probe(PwshProbeResult::Missing).unwrap_err();
        assert!(missing.to_string().contains("PowerShell 7+ (pwsh)"));
        assert!(missing.to_string().contains("winget install Microsoft.PowerShell"));

        let failed = evaluate_pwsh_probe(PwshProbeResult::Failed {
            detail: "access denied".to_owned(),
        })
        .unwrap_err();
        assert!(failed.to_string().contains("access denied"));

        let unreadable = evaluate_pwsh_probe(PwshProbeResult::Unreadable {
            output: "junk".to_owned(),
        })
        .unwrap_err();
        assert!(unreadable.to_string().contains("junk"));
    }

    #[test]
    fn parses_pwsh_major_version_lines() {
        assert_eq!(parse_pwsh_major_output("7\r\n"), Some(7));
        assert_eq!(parse_pwsh_major_output("  8 \n"), Some(8));
        assert_eq!(parse_pwsh_major_output("not-a-number"), None);
    }
}
