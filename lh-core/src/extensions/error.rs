//! The extensions feature error: one variant per failed operation, each
//! rendering through the message catalog and naming the extension involved.

use rust_i18n::t;

use super::{
    manifest::TrustError,
    strings::{
        COMPILE_FAILED, DISCOVERY_READ, ENTRY_MISSING, LOAD_FAILED, PROJECT_PROVIDER,
        REGISTRATION_UNDECLARED, TRUST_REQUIRED, TRUST_STORE,
    },
};

#[derive(Debug)]
pub enum ExtensionError {
    DiscoveryRead { name: String, detail: String },
    Manifest { name: String, detail: String },
    EntryMissing { name: String, path: String },
    ProjectProvider { name: String },
    TrustRequired { name: String },
    Trust(TrustError),
    Compile { name: String, detail: String },
    Load { name: String, detail: String },
    RegistrationUndeclared { name: String, kind: String },
}

impl std::fmt::Display for ExtensionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::DiscoveryRead { name, detail } => t!(
                DISCOVERY_READ,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::Manifest { name, detail } => {
                t!(LOAD_FAILED, name = name.as_str(), detail = detail.as_str()).to_string()
            }
            Self::EntryMissing { name, path } => {
                t!(ENTRY_MISSING, name = name.as_str(), path = path.as_str()).to_string()
            }
            Self::ProjectProvider { name } => {
                t!(PROJECT_PROVIDER, name = name.as_str()).to_string()
            }
            Self::TrustRequired { name } => t!(TRUST_REQUIRED, name = name.as_str()).to_string(),
            Self::Trust(source) => t!(TRUST_STORE, detail = source.to_string()).to_string(),
            Self::Compile { name, detail } => t!(
                COMPILE_FAILED,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::Load { name, detail } => {
                t!(LOAD_FAILED, name = name.as_str(), detail = detail.as_str()).to_string()
            }
            Self::RegistrationUndeclared { name, kind } => t!(
                REGISTRATION_UNDECLARED,
                name = name.as_str(),
                kind = kind.as_str()
            )
            .to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for ExtensionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Trust(source) => Some(source),
            _ => None,
        }
    }
}

impl From<TrustError> for ExtensionError {
    fn from(source: TrustError) -> Self {
        Self::Trust(source)
    }
}
