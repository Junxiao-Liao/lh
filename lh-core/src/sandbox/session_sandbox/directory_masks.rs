use std::{fs, time::Duration};

use microsandbox::Sandbox;
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::sandbox::{error::SandboxError, mount_plan::DirectoryMask, strings::MASK_MISSING};

const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const MASK_FILE_SYSTEM: &str = "tmpfs";

pub(super) fn create_host_directories(masks: &[DirectoryMask]) -> Result<(), SandboxError> {
    masks.iter().try_for_each(|mask| {
        fs::create_dir_all(&mask.host).map_err(|error| not_hidden(mask, error.to_string()))
    })
}

pub(super) async fn verify(
    sandbox: &Sandbox,
    masks: &[DirectoryMask],
    cancel: &CancellationToken,
) -> Result<(), SandboxError> {
    for mask in masks {
        let guest = mask.guest.display().to_string();
        let output = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            result = sandbox.exec_with("stat", move |exec| {
                exec.args(["-f", "-c", "%T", guest.as_str()]).timeout(CHECK_TIMEOUT)
            }) => result.map_err(|error| not_hidden(mask, error.to_string()))?,
        };
        let file_system = output.stdout().unwrap_or_default();
        if !output.status().success || file_system.trim() != MASK_FILE_SYSTEM {
            return Err(not_hidden(mask, t!(MASK_MISSING).to_string()));
        }
    }
    Ok(())
}

fn not_hidden(mask: &DirectoryMask, detail: String) -> SandboxError {
    SandboxError::StateNotHidden {
        directory: mask.host.clone(),
        detail,
    }
}
