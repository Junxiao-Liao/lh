use std::path::PathBuf;

use rust_i18n::t;

use crate::{
    extensions::{
        manifest::TrustError,
        strings::{
            INSTALL_ALREADY_INSTALLED, INSTALL_DATABASE, INSTALL_ENTRY_ESCAPES,
            INSTALL_ENTRY_MISSING, INSTALL_EXTENSION_NOT_FOUND, INSTALL_GIT_FAILED,
            INSTALL_INTERRUPTED, INSTALL_INVALID_MANIFEST, INSTALL_INVALID_NAME,
            INSTALL_INVALID_SOURCE, INSTALL_IO, INSTALL_NO_PROVENANCE, INSTALL_NOT_A_DIRECTORY,
            INSTALL_NOT_INSTALLED, INSTALL_OVERRIDE_EXISTS, INSTALL_OVERRIDE_NOT_FOUND,
            INSTALL_PROJECT_PROVIDER, INSTALL_SOURCE_NOT_FOUND, INSTALL_SYMLINK_FORBIDDEN,
            INSTALL_TARGET_EXISTS, INSTALL_TRUST, INSTALL_VERIFY_FAILED,
        },
    },
    store::{DatabaseError, TimestampMs},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum InstallScope {
    User,
    Project,
}

impl InstallScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "global",
            Self::Project => "project",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallSourceKind {
    Git,
    Local,
}

impl InstallSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Local => "local",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "git" => Some(Self::Git),
            "local" => Some(Self::Local),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitSource {
    pub repo: String,
    pub host: String,
    pub path: String,
    pub git_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallSource {
    Git(GitSource),
    Local(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallRecord {
    pub extension_name: String,
    pub scope: InstallScope,
    pub source_kind: InstallSourceKind,
    pub source_spec: String,
    pub git_repo: Option<String>,
    pub git_ref: Option<String>,
    pub git_commit: Option<String>,
    pub installed_at_ms: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledExtension {
    pub record: InstallRecord,
    pub left_out_links: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedExtension {
    pub name: String,
    pub version: Option<String>,
    pub scope: InstallScope,
    pub is_override: bool,
    pub shadowed_by: Option<String>,
    pub directory: PathBuf,
    pub read_only: bool,
    pub provenance: Option<InstallRecord>,
    pub trusted: Option<bool>,
    pub manifest_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyResult {
    pub name: String,
    pub source_name: String,
    pub scope: InstallScope,
    pub directory: PathBuf,
    pub is_override: bool,
    pub left_out_links: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncEntry {
    pub name: String,
    pub scope: InstallScope,
    pub source_spec: String,
    pub previous_commit: Option<String>,
    pub current_commit: Option<String>,
    pub has_override: bool,
    pub changed: bool,
    pub left_out_links: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct SyncOutcome {
    pub name: String,
    pub result: Result<SyncEntry, InstallError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyReport {
    pub name: String,
    pub version: String,
    pub directory: PathBuf,
    pub primitives: Vec<String>,
    pub kinds: Vec<String>,
    pub tools: Vec<String>,
    pub commands: Vec<String>,
    pub hooks: Vec<String>,
    pub catalog_readers: Vec<String>,
    pub provider_id: Option<String>,
    pub config_keys: Vec<String>,
    pub secrets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScaffoldFile {
    pub relative_path: &'static str,
    pub contents: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScaffoldPlan {
    pub name: String,
    pub directory: PathBuf,
    pub files: Vec<ScaffoldFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StarterExtensionSpec {
    pub name: String,
    pub kind: String,
    pub version: String,
    pub description: String,
    pub primitives: Vec<String>,
}

impl StarterExtensionSpec {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: "tool".to_owned(),
            version: String::new(),
            description: String::new(),
            primitives: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub enum InstallError {
    InvalidName(String),
    InvalidSource(String),
    TargetExists(PathBuf),
    AlreadyInstalled {
        name: String,
        scope: InstallScope,
        source: String,
    },
    OverrideAlreadyExists {
        name: String,
        scope: InstallScope,
    },
    OverrideNotFound {
        name: String,
        scope: InstallScope,
    },
    NoProvenance {
        name: String,
        scope: InstallScope,
    },
    ExtensionNotFound(String),
    VerifyFailed {
        name: String,
        detail: String,
    },
    SourceNotFound(PathBuf),
    NotADirectory(PathBuf),
    SymlinkForbidden(PathBuf),
    InvalidManifest {
        path: PathBuf,
        detail: String,
    },
    ProjectProviderForbidden {
        name: String,
    },
    EntryMissing {
        name: String,
        path: PathBuf,
    },
    EntryEscapesDirectory {
        name: String,
        entry: String,
    },
    GitFailed {
        command: String,
        detail: String,
    },
    NotInstalled {
        target: String,
        scope: InstallScope,
    },
    Io {
        operation: std::borrow::Cow<'static, str>,
        path: PathBuf,
        detail: String,
    },
    Database(DatabaseError),
    Trust(TrustError),
    Interrupted,
}

impl From<DatabaseError> for InstallError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl From<TrustError> for InstallError {
    fn from(source: TrustError) -> Self {
        Self::Trust(source)
    }
}

impl InstallError {
    fn format_state_message(&self) -> Option<String> {
        Some(match self {
            Self::InvalidName(name) => t!(INSTALL_INVALID_NAME, name = name.as_str()).to_string(),
            Self::InvalidSource(source) => {
                t!(INSTALL_INVALID_SOURCE, source = source.as_str()).to_string()
            }
            Self::TargetExists(path) => {
                t!(INSTALL_TARGET_EXISTS, path = path.display().to_string()).to_string()
            }
            Self::AlreadyInstalled {
                name,
                scope,
                source,
            } => t!(
                INSTALL_ALREADY_INSTALLED,
                name = name.as_str(),
                scope = scope.as_str(),
                source = source.as_str()
            )
            .to_string(),
            Self::OverrideAlreadyExists { name, scope } => t!(
                INSTALL_OVERRIDE_EXISTS,
                name = name.as_str(),
                scope = scope.as_str()
            )
            .to_string(),
            Self::OverrideNotFound { name, scope } => t!(
                INSTALL_OVERRIDE_NOT_FOUND,
                name = name.as_str(),
                scope = scope.as_str()
            )
            .to_string(),
            Self::NoProvenance { name, scope } => t!(
                INSTALL_NO_PROVENANCE,
                name = name.as_str(),
                scope = scope.as_str()
            )
            .to_string(),
            Self::ExtensionNotFound(name) => {
                t!(INSTALL_EXTENSION_NOT_FOUND, name = name.as_str()).to_string()
            }
            Self::VerifyFailed { name, detail } => t!(
                INSTALL_VERIFY_FAILED,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::NotInstalled { target, scope } => t!(
                INSTALL_NOT_INSTALLED,
                target = target.as_str(),
                scope = scope.as_str()
            )
            .to_string(),
            Self::Interrupted => t!(INSTALL_INTERRUPTED).to_string(),
            _ => return None,
        })
    }

    fn format_io_or_manifest_message(&self) -> String {
        match self {
            Self::SourceNotFound(path) => {
                t!(INSTALL_SOURCE_NOT_FOUND, path = path.display().to_string()).to_string()
            }
            Self::NotADirectory(path) => {
                t!(INSTALL_NOT_A_DIRECTORY, path = path.display().to_string()).to_string()
            }
            Self::SymlinkForbidden(path) => {
                t!(INSTALL_SYMLINK_FORBIDDEN, path = path.display().to_string()).to_string()
            }
            Self::InvalidManifest { path, detail } => t!(
                INSTALL_INVALID_MANIFEST,
                path = path.display().to_string(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::ProjectProviderForbidden { name } => {
                t!(INSTALL_PROJECT_PROVIDER, name = name.as_str()).to_string()
            }
            Self::EntryMissing { name, path } => t!(
                INSTALL_ENTRY_MISSING,
                name = name.as_str(),
                path = path.display().to_string()
            )
            .to_string(),
            Self::EntryEscapesDirectory { name, entry } => t!(
                INSTALL_ENTRY_ESCAPES,
                name = name.as_str(),
                entry = entry.as_str()
            )
            .to_string(),
            Self::GitFailed { command, detail } => t!(
                INSTALL_GIT_FAILED,
                command = command.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::Io {
                operation,
                path,
                detail,
            } => t!(
                INSTALL_IO,
                operation = operation.as_ref(),
                path = path.display().to_string(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::Database(source) => t!(INSTALL_DATABASE, detail = source.to_string()).to_string(),
            Self::Trust(source) => t!(INSTALL_TRUST, detail = source.to_string()).to_string(),
            _ => String::new(),
        }
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self
            .format_state_message()
            .unwrap_or_else(|| self.format_io_or_manifest_message());
        formatter.write_str(&text)
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::Trust(source) => Some(source),
            _ => None,
        }
    }
}
