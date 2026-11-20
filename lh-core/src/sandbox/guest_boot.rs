//! Guest boot seeding: create a user matching the host user's name and numeric
//! ids so `~` and the mounted project path agree, and seed the git identity. The
//! identity is a configuration value (falling back to the host's git config),
//! never a credential; the guest home is guest-local and holds no host dotfiles.

use std::time::Duration;

use microsandbox::Sandbox;

use super::{error::SandboxError, mount_plan::GuestIdentity, settings::SandboxSettings};

const BOOT_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn seed(
    sandbox: &Sandbox,
    identity: &GuestIdentity,
    settings: &SandboxSettings,
) -> Result<(), SandboxError> {
    let user = identity.user.as_str();
    let exists = sandbox
        .exec_with("id", |exec| exec.args([user]).timeout(BOOT_TIMEOUT))
        .await
        .map(|output| output.status().success)
        .unwrap_or(false);
    if !exists {
        create_user(sandbox, identity).await?;
    }
    let (name, email) = resolve_git_identity(settings);
    if let Some(name) = name {
        run(
            sandbox,
            "git",
            &["config", "--global", "user.name", name.as_str()],
            Some(user),
        )
        .await?;
    }
    if let Some(email) = email {
        run(
            sandbox,
            "git",
            &["config", "--global", "user.email", email.as_str()],
            Some(user),
        )
        .await?;
    }
    Ok(())
}

/// Create the guest user with the host's numeric ids so workspace ownership
/// matches; `-o` tolerates an image account already holding the id.
async fn create_user(sandbox: &Sandbox, identity: &GuestIdentity) -> Result<(), SandboxError> {
    let user = identity.user.as_str();
    let uid = identity.uid.to_string();
    let gid = identity.gid.to_string();
    run(sandbox, "groupadd", &["-g", &gid, "-o", user], None).await?;
    run(
        sandbox,
        "useradd",
        &["-m", "-u", &uid, "-o", "-g", &gid, user],
        None,
    )
    .await
}

async fn run(
    sandbox: &Sandbox,
    program: &str,
    args: &[&str],
    user: Option<&str>,
) -> Result<(), SandboxError> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let user = user.map(str::to_owned);
    let output = sandbox
        .exec_with(program, move |exec| {
            let exec = exec.args(args).timeout(BOOT_TIMEOUT);
            match user {
                Some(user) => exec.user(user),
                None => exec,
            }
        })
        .await
        .map_err(|error| SandboxError::BootFailed {
            detail: error.to_string(),
        })?;
    if output.status().success {
        Ok(())
    } else {
        Err(SandboxError::BootFailed {
            detail: format!(
                "{program} exited {}: {}",
                output.status().code,
                output.stderr().unwrap_or_default()
            ),
        })
    }
}

/// The configured identity, falling back to the host's git config when unset.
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