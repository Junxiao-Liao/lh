use rust_i18n::t;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use sha2::{Digest, Sha256};

use crate::{
    configuration::WriteScope,
    extensions::{
        capability::registration::{
            CatalogReaderRegistration, CommandRegistration, HookKind, Registration,
            ToolRegistration,
        },
        error::ExtensionError,
        launch_settings::{providers_of_launch, switched_on_at_launch, with_launch_defaults},
        lua::ExtensionRuntime,
        manifest::{
            ConfigKeyDecl, Primitive, SecretDecl,
            discovery::{self, DiscoveredExtension, SourceKind},
            trust::TrustStore,
        },
        state::{ExtensionStateRecord, ExtensionStateStore},
        strings::{TRUST_ADDS, TRUST_SUBJECT, TRUST_USES},
    },
    provider::ProviderDeclaration,
    store::{LazyDatabase, TimestampMs},
};

pub use crate::extension_trust::{FailClosedTrust, TrustDecider};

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
    pub default_enabled: bool,
    pub enabled: bool,
    pub enabled_scope: Option<WriteScope>,
    pub scripted: Option<ScriptedExtension>,
    pub provider: Option<ProviderDeclaration>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<SecretDecl>,
}

pub struct LoadedExtensions {
    pub extensions: Vec<LoadedExtension>,
    pub errors: Arc<Vec<ExtensionError>>,
}

impl LoadedExtensions {
    pub(crate) fn for_new_session(&self) -> Self {
        Self {
            extensions: with_own_states(&self.extensions),
            errors: Arc::clone(&self.errors),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }
}

pub(crate) fn with_own_states(extensions: &[LoadedExtension]) -> Vec<LoadedExtension> {
    extensions
        .iter()
        .cloned()
        .map(|extension| LoadedExtension {
            scripted: extension.scripted.map(|scripted| ScriptedExtension {
                runtime: Arc::new(scripted.runtime.with_own_state()),
                ..scripted
            }),
            ..extension
        })
        .collect()
}

pub(crate) struct LoadRequest<'a> {
    pub(crate) workspace_root: &'a Path,
    pub(crate) home: &'a Path,
    pub(crate) explicit: &'a [PathBuf],
    pub(crate) project_database: LazyDatabase,
    pub(crate) user_database: LazyDatabase,
    pub(crate) trust: &'a dyn TrustDecider,
    pub(crate) interrupt: Arc<AtomicBool>,
    pub(crate) now: TimestampMs,
}

pub(crate) async fn load(request: LoadRequest<'_>) -> LoadedExtensions {
    let LoadRequest {
        workspace_root,
        home,
        explicit,
        project_database,
        user_database,
        trust,
        interrupt,
        now,
    } = request;
    let trust_store = TrustStore::new(project_database.clone());
    let state_store = ExtensionStateStore::new(project_database.clone(), user_database.clone());
    let mcp_store = crate::mcp::McpServerStore::new(project_database, user_database);
    let has_enabled_mcp_servers = mcp_store.has_enabled_servers().await.unwrap_or(false);
    let state_map = state_store.list_map().await.unwrap_or_default();
    let switched_on = switched_on_at_launch();
    let (mut extensions, mut errors): (Vec<_>, Vec<_>) = (Vec::new(), Vec::new());
    for provider in providers_of_launch() {
        match provider {
            Ok(provider) => extensions.push(provider),
            Err(error) => errors.push(error),
        }
    }
    let from_launch: Vec<_> = extensions
        .iter()
        .map(|extension: &LoadedExtension| extension.name.clone())
        .collect();
    for discovered in discovery::discover(workspace_root, home, explicit) {
        let discovered = match discovered {
            Ok(discovered) => discovered,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        if from_launch.contains(&discovered.manifest.name) {
            continue;
        }
        let state_record = state_map.get(&discovered.manifest.name);
        match load_one(LoadOneRequest {
            discovered: &discovered,
            state_record,
            is_switched_on: switched_on.contains(&discovered.manifest.name),
            has_enabled_mcp_servers,
            trust_store: &trust_store,
            trust,
            interrupt: Arc::clone(&interrupt),
            now,
        })
        .await
        {
            Ok(loaded) => extensions.push(loaded),
            Err(error) => errors.push(error),
        }
    }
    LoadedExtensions {
        extensions,
        errors: Arc::new(errors),
    }
}

struct LoadOneRequest<'a> {
    discovered: &'a DiscoveredExtension,
    state_record: Option<&'a ExtensionStateRecord>,
    is_switched_on: bool,
    has_enabled_mcp_servers: bool,
    trust_store: &'a TrustStore,
    trust: &'a dyn TrustDecider,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
}

async fn load_one(request: LoadOneRequest<'_>) -> Result<LoadedExtension, ExtensionError> {
    let LoadOneRequest {
        discovered,
        state_record,
        is_switched_on,
        has_enabled_mcp_servers,
        trust_store,
        trust,
        interrupt,
        now,
    } = request;
    let manifest = &discovered.manifest;
    let name = manifest.name.clone();
    if discovered.source.is_project() && manifest.provider.is_some() {
        return Err(ExtensionError::ProjectProvider { name });
    }

    let (enabled, enabled_scope) = match state_record {
        Some(record) => (record.enabled, Some(record.scope)),
        None => (manifest.default_enabled, None),
    };
    let enabled = enabled || is_switched_on;

    if !enabled
        || (manifest.name == "mcp"
            && manifest.primitives.contains(&Primitive::Mcp)
            && !has_enabled_mcp_servers)
    {
        return Ok(build_loaded_extension(
            discovered,
            enabled,
            enabled_scope,
            None,
        ));
    }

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
        let entry_source = entry_loaded
            .as_ref()
            .map_or("", |(_, source)| source.as_str());
        ensure_project_trusted(discovered, entry_source, trust_store, trust, now).await?;
    }

    let scripted = match entry_loaded {
        Some((entry_path, entry_source)) => {
            Some(load_scripted_extension(manifest, &entry_path, &entry_source, interrupt).await?)
        }
        None => None,
    };

    Ok(build_loaded_extension(
        discovered,
        true,
        enabled_scope,
        scripted,
    ))
}

fn build_loaded_extension(
    discovered: &DiscoveredExtension,
    enabled: bool,
    enabled_scope: Option<WriteScope>,
    scripted: Option<ScriptedExtension>,
) -> LoadedExtension {
    let manifest = &discovered.manifest;
    LoadedExtension {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        directory: discovered.directory.clone(),
        source: discovered.source,
        default_enabled: manifest.default_enabled,
        enabled,
        enabled_scope,
        scripted,
        provider: manifest.provider.clone(),
        config_keys: with_launch_defaults(&manifest.name, &manifest.config_keys),
        secrets: manifest.secrets.clone(),
    }
}

async fn ensure_project_trusted(
    discovered: &DiscoveredExtension,
    entry_source: &str,
    trust_store: &TrustStore,
    trust: &dyn TrustDecider,
    now: TimestampMs,
) -> Result<(), ExtensionError> {
    let manifest = &discovered.manifest;
    let name = &manifest.name;
    let hash = source_hash(&discovered.raw_manifest, entry_source);
    if trust_store.is_trusted(name, &hash).await? {
        return Ok(());
    }
    let summary = trust_summary(discovered);
    if !trust.decide(name, &summary).await {
        return Err(ExtensionError::TrustRequired { name: name.clone() });
    }
    trust_store.trust(name, &hash, now).await?;
    Ok(())
}

fn trust_summary(discovered: &DiscoveredExtension) -> String {
    let manifest = &discovered.manifest;
    let kinds: Vec<_> = manifest.kinds.iter().map(|kind| kind.as_str()).collect();
    let primitives: Vec<_> = manifest
        .primitives
        .iter()
        .map(|primitive| primitive.as_str())
        .collect();
    let subject = t!(
        TRUST_SUBJECT,
        name = manifest.name.as_str(),
        version = manifest.version.as_str(),
        directory = discovered.directory.display().to_string()
    );
    let adds = (!kinds.is_empty()).then(|| t!(TRUST_ADDS, kinds = kinds.join(", ")));
    let uses = (!primitives.is_empty()).then(|| t!(TRUST_USES, primitives = primitives.join(", ")));
    [Some(subject), adds, uses]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

async fn load_scripted_extension(
    manifest: &crate::extensions::manifest::Manifest,
    entry_path: &Path,
    entry_source: &str,
    interrupt: Arc<AtomicBool>,
) -> Result<ScriptedExtension, ExtensionError> {
    let chunk_name = format!("@{}", entry_path.display());
    let (runtime, registrations) = ExtensionRuntime::load(
        &chunk_name,
        entry_source,
        manifest.kinds.clone(),
        manifest.primitives.clone(),
        manifest.config_key_names(),
        interrupt,
    )
    .await
    .map_err(|error| ExtensionError::Load {
        name: manifest.name.clone(),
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
    Ok(ScriptedExtension {
        runtime: Arc::new(runtime),
        declared: manifest.primitives.clone(),
        tools,
        commands,
        hooks,
        readers,
    })
}

pub(crate) fn source_hash(manifest_text: &str, entry: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(manifest_text.as_bytes());
    hasher.update(entry.as_bytes());
    let hash = hasher.finalize();
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
