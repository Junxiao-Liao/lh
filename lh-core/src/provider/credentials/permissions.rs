use std::path::Path;

use super::store::CredentialError;

/// Restricts the credential database to owner-only access (0600). The secret
/// columns are plaintext, so the file permissions are the protection boundary.
#[cfg(unix)]
pub(crate) fn restrict_to_owner(path: &Path) -> Result<(), CredentialError> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|source| {
        CredentialError::Permissions {
            path: path.to_path_buf(),
            source,
        }
    })
}

#[cfg(not(unix))]
pub(crate) fn restrict_to_owner(_path: &Path) -> Result<(), CredentialError> {
    Ok(())
}
