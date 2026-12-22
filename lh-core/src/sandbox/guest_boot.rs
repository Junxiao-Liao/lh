use rust_i18n::t;
use std::time::Duration;

use microsandbox::Sandbox;
use tokio_util::sync::CancellationToken;

use super::{error::SandboxError, mount_plan::GuestIdentity, settings::SandboxSettings};

const BOOT_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn seed(
    sandbox: &Sandbox,
    identity: &GuestIdentity,
    settings: &SandboxSettings,
    cancel: &CancellationToken,
) -> Result<(), SandboxError> {
    if cancel.is_cancelled() {
        return Err(SandboxError::Interrupted);
    }
    let user = identity.user.as_str();
    let home = identity.home.as_str();
    let exists = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
        result = sandbox.exec_with("id", |exec| exec.args([user]).timeout(BOOT_TIMEOUT)) => {
            result.map(|output| output.status().success).unwrap_or(false)
        }
    };
    if !exists {
        create_user(sandbox, identity, cancel).await?;
    }
    let uid_gid = format!("{}:{}", identity.uid, identity.gid);
    run(sandbox, "mkdir", &["-p", home], None, None, cancel).await?;
    run(sandbox, "chown", &[&uid_gid, home], None, None, cancel).await?;
    let (name, email) = resolve_git_identity(settings);
    if let Some(name) = name {
        run(
            sandbox,
            "git",
            &["config", "--global", "user.name", name.as_str()],
            Some(user),
            Some(home),
            cancel,
        )
        .await?;
    }
    if let Some(email) = email {
        run(
            sandbox,
            "git",
            &["config", "--global", "user.email", email.as_str()],
            Some(user),
            Some(home),
            cancel,
        )
        .await?;
    }
    Ok(())
}

async fn create_user(
    sandbox: &Sandbox,
    identity: &GuestIdentity,
    cancel: &CancellationToken,
) -> Result<(), SandboxError> {
    let user = identity.user.as_str();
    let uid = identity.uid.to_string();
    let gid = identity.gid.to_string();
    run(
        sandbox,
        "groupadd",
        &["-g", &gid, "-o", user],
        None,
        None,
        cancel,
    )
    .await?;
    run(
        sandbox,
        "useradd",
        &[
            "-m",
            "-d",
            identity.home.as_str(),
            "-u",
            &uid,
            "-o",
            "-g",
            &gid,
            user,
        ],
        None,
        None,
        cancel,
    )
    .await
}

async fn run(
    sandbox: &Sandbox,
    program: &str,
    args: &[&str],
    user: Option<&str>,
    home: Option<&str>,
    cancel: &CancellationToken,
) -> Result<(), SandboxError> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let user = user.map(str::to_owned);
    let home = home.map(str::to_owned);
    let output = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
        result = sandbox.exec_with(program, move |exec| {
            let exec = exec.args(args).timeout(BOOT_TIMEOUT);
            let exec = match user {
                Some(user) => exec.user(user),
                None => exec,
            };
            match home {
                Some(home) => exec.env("HOME", home),
                None => exec,
            }
        }) => {
            result.map_err(|error| SandboxError::BootFailed {
                detail: error.to_string(),
            })?
        }
    };
    if output.status().success {
        Ok(())
    } else {
        Err(SandboxError::BootFailed {
            detail: t!(
                crate::sandbox::strings::PROGRAM_EXITED,
                program = program,
                status = output.status().code,
                stderr = output.stderr().unwrap_or_default()
            )
            .to_string(),
        })
    }
}

fn resolve_git_identity(settings: &SandboxSettings) -> (Option<String>, Option<String>) {
    let name = non_empty(&settings.git_name).or_else(|| host_git_value("user.name"));
    let email = non_empty(&settings.git_email).or_else(|| host_git_value("user.email"));
    (name, email)
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn host_git_value(key: &str) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["config", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    non_empty(&String::from_utf8_lossy(&output.stdout))
}
