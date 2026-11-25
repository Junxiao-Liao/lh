pub mod discovery;
pub mod schema;
pub mod trust;

pub use discovery::{DiscoveredExtension, SourceKind};
pub use schema::{ConfigKeyDecl, Kind, Manifest, ManifestError, Primitive, SecretDecl, parse};
pub use trust::{TrustError, TrustRecord, TrustStore};
