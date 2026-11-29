use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use sha2::{Digest, Sha256};

use crate::{
    extensions::{
        capability::registration::{
            CatalogReaderRegistration, CommandRegistration, HookKind, Registration,
            ToolRegistration,
        },
        error::ExtensionError,
        lua::ExtensionRuntime,
        manifest::{
            AcpAgentDeclaration, ConfigKeyDecl, Primitive, SecretDecl,
            discovery::{self, DiscoveredExtension, SourceKind},
            trust::TrustStore,
        },
    },
    provider::ProviderDeclaration,
    store::{LazyDatabase, TimestampMs},
};

#[async_trait::async_trait]
pub trait TrustDecider: Send + Sync {
    async fn decide(&self, extension_name: &str, manifest_summary: &str) -> bool;
}

pub struct FailClosedTrust;

#[async_trait::async_trait]
impl TrustDecider for FailClosedTrust {
    async fn decide(&self, _extension_name: &str, _manifest_summary: &str) -> bool {
        false
    }
}

#[derive(Clone)]
pub struct ScriptedExtension {
    pub runtime: Arc<ExtensionRuntime>,
    pub declared: Vec<Primitive>,
    pub tools: Vec<ToolRegistration>,
    pub commands: Vec<CommandRegistration>,
    pub hooks: Vec<HookKind>,
    pub readers: Vec<CatalogReaderRegistration>,
}

#[derive(Clone)]
pub struct LoadedExtension {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub directory: PathBuf,
    pub source: SourceKind,
    pub scripted: Option<ScriptedExtension>,
    pub provider: Option<ProviderDeclaration>,
    pub acp_agent: Option<AcpAgentDeclaration>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<SecretDecl>,
}

pub struct LoadedExtensions {
    pub extensions: Vec<LoadedExtension>,
    pub errors: Vec<ExtensionError>,
}

impl LoadedExtensions {
    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }
}

pub(crate) async fn load(
    workspace_root: &Path,
    home: &Path,
    explicit: &[PathBuf],
    project_database: LazyDatabase,
    trust: &dyn TrustDecider,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> LoadedExtensions {
    let trust_store = TrustStore::new(project_database);
    let mut extensions = Vec::new();
    let mut errors = Vec::new();
    for discovered in discovery::discover(workspace_root, home, explicit) {
        let discovered = match discovered {
            Ok(discovered) => discovered,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        match load_one(
            &discovered,
            &trust_store,
            trust,
            Arc::clone(&interrupt),
            now,
        )
        .await
        {
            Ok(loaded) => extensions.push(loaded),
            Err(error) => errors.push(error),
        }
    }
    LoadedExtensions { extensions, errors }
}

async fn load_one(
    discovered: &DiscoveredExtension,
    trust_store: &TrustStore,
    trust: &dyn TrustDecider,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> Result<LoadedExtension, ExtensionError> {
    let manifest = &discovered.manifest;
    let name = manifest.name.clone();
    if discovered.source.is_project() && manifest.provider.is_some() {
        return Err(ExtensionError::ProjectProvider { name });
    }

    let manifest_text = std::fs::read_to_string(discovered.directory.join("extension.toml"))
        .map_err(|error| ExtensionError::DiscoveryRead {
            name: name.clone(),
            detail: error.to_string(),
        })?;
    let entry_loaded = match &manifest.entry {
        Some(entry_rel) => {
            let entry_path = discovered.directory.join(entry_rel);
            let entry_source =
                std::fs::read_to_string(&entry_path).map_err(|_| ExtensionError::EntryMissing {
                    name: name.clone(),
                    path: entry_path.display().to_string(),
                })?;
            Some((entry_path, entry_source))
        }
        None => None,
    };

    if discovered.source.is_project() {
        let hash = source_hash(
            &manifest_text,
            entry_loaded
                .as_ref()
                .map_or("", |(_, source)| source.as_str()),
        );
        if !trust_store.is_trusted(&name, &hash).await? {
            let mut summary = format!(
                "{} {} ({})\nprimitives: {:?}\nkinds: {:?}",
                name,
                manifest.version,
                discovered.source.label(),
                manifest
                    .primitives
                    .iter()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>(),
                manifest
                    .kinds
                    .iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>(),
            );
            if let Some(acp_agent) = &manifest.acp_agent {
                summary.push_str(&format!(
                    "\nacp_agent: {} ({}{})",
                    acp_agent.name,
                    acp_agent.command,
                    if acp_agent.args.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", acp_agent.args.join(" "))
                    }
                ));
            }
            if !trust.decide(&name, &summary).await {
                return Err(ExtensionError::TrustRequired { name });
            }
            trust_store.trust(&name, &hash, now).await?;
        }
    }

    let scripted = if let Some((entry_path, entry_source)) = entry_loaded {
        let chunk_name = format!("@{}", entry_path.display());
        let (runtime, registrations) = ExtensionRuntime::load_named(
            &chunk_name,
            &entry_source,
            manifest.kinds.clone(),
            manifest.primitives.clone(),
            !manifest.config_keys.is_empty(),
            interrupt,
        )
        .await
        .map_err(|error| ExtensionError::Load {
            name: name.clone(),
            detail: error.to_string(),
        })?;

        let mut tools = Vec::new();
        let mut commands = Vec::new();
        let mut hooks = Vec::new();
        let mut readers = Vec::new();
        for registration in registrations {
            match registration {
                Registration::Tool(tool) => tools.push(tool),
                Registration::Command(command) => commands.push(command),
                Registration::Hook(hook) => hooks.push(hook.hook),
                Registration::CatalogReader(reader) => readers.push(reader),
            }
        }
        Some(ScriptedExtension {
            runtime: Arc::new(runtime),
            declared: manifest.primitives.clone(),
            tools,
            commands,
            hooks,
            readers,
        })
    } else {
        None
    };

    Ok(LoadedExtension {
        name,
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        directory: discovered.directory.clone(),
        source: discovered.source,
        scripted,
        provider: manifest.provider.clone(),
        acp_agent: manifest.acp_agent.clone(),
        config_keys: manifest.config_keys.clone(),
        secrets: manifest.secrets.clone(),
    })
}

pub(crate) fn source_hash(manifest_text: &str, entry: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(manifest_text.as_bytes());
    hasher.update(entry.as_bytes());
    let hash = hasher.finalize();
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
