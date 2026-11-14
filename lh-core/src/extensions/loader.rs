//! Loads extensions end to end: discover, enforce the project provider rule and
//! one-time trust, compile through the cache, start the VM, and collect the
//! registrations the code declares against the manifest's kinds. A failing
//! extension is reported and skipped; the rest still load.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use sha2::{Digest, Sha256};

use crate::{
    extensions::{
        bytecode_cache, cache_key,
        capability::registration::{
            CatalogReaderRegistration, CommandRegistration, HookKind, Registration,
            ToolRegistration,
        },
        error::ExtensionError,
        manifest::{
            Kind, Primitive,
            discovery::{self, DiscoveredExtension, SourceKind},
            trust::TrustStore,
        },
        scheme::{
            EffectHandler, ExtensionRuntime,
            compile::{self, CompileError},
            sexpr::Sexpr,
        },
        strings::REGISTRATION_UNDECLARED,
    },
    project_state::extension_cache_directory,
    provider::ProviderDeclaration,
    store::{LazyDatabase, TimestampMs},
};

use rust_i18n::t;

/// The frontend's one-time project trust decision. The default fails closed;
/// the interactive prompt arrives with the frontend.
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
pub struct LoadedExtension {
    pub name: String,
    pub runtime: Arc<ExtensionRuntime>,
    pub declared: Vec<Primitive>,
    pub tools: Vec<ToolRegistration>,
    pub commands: Vec<CommandRegistration>,
    pub hooks: Vec<HookKind>,
    pub readers: Vec<CatalogReaderRegistration>,
    pub provider: Option<ProviderDeclaration>,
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
            workspace_root,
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
    workspace_root: &Path,
    discovered: &DiscoveredExtension,
    trust_store: &TrustStore,
    trust: &dyn TrustDecider,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> Result<LoadedExtension, ExtensionError> {
    let manifest = &discovered.manifest;
    let name = manifest.name.clone();
    if discovered.source == SourceKind::Project && manifest.provider.is_some() {
        return Err(ExtensionError::ProjectProvider { name });
    }

    let manifest_text = std::fs::read_to_string(discovered.directory.join("extension.toml"))
        .map_err(|error| ExtensionError::DiscoveryRead {
            name: name.clone(),
            detail: error.to_string(),
        })?;
    let entry_path = discovered.directory.join(&manifest.entry);
    let entry = std::fs::read_to_string(&entry_path).map_err(|_| ExtensionError::EntryMissing {
        name: name.clone(),
        path: entry_path.display().to_string(),
    })?;

    if discovered.source == SourceKind::Project {
        let hash = source_hash(&manifest_text, &entry);
        if !trust_store.is_trusted(&name, &hash).await? {
            let summary = format!(
                "{} {}\nprimitives: {:?}\nkinds: {:?}",
                name,
                manifest.version,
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
            if !trust.decide(&name, &summary).await {
                return Err(ExtensionError::TrustRequired { name });
            }
            trust_store.trust(&name, &hash, now).await?;
        }
    }

    let source = compile::extension_source(&entry);
    let cache_directory = extension_cache_directory(workspace_root, &name);
    let file_name = cache_key::cache_file_name(&source, &compile::compiler_fingerprint());
    let bytecode = match bytecode_cache::read(&cache_directory, &file_name) {
        Some(bytecode) => bytecode,
        None => {
            let bytecode = compile::compile(&source, Arc::clone(&interrupt)).map_err(|error| {
                ExtensionError::Compile {
                    name: name.clone(),
                    detail: compile_detail(&error),
                }
            })?;
            let _ = bytecode_cache::write(&cache_directory, &file_name, &bytecode);
            bytecode
        }
    };

    let runtime = Arc::new(ExtensionRuntime::start(bytecode, interrupt));
    let mut collector = RegisterCollector {
        kinds: manifest.kinds.clone(),
        registrations: Vec::new(),
    };
    let registered = runtime
        .dispatch("register", Sexpr::List(vec![]), &mut collector)
        .await
        .map_err(|error| ExtensionError::Load {
            name: name.clone(),
            detail: error.to_string(),
        })?;
    if registered
        .as_list()
        .and_then(|items| items.first())
        .and_then(Sexpr::as_symbol)
        == Some("error")
    {
        return Err(ExtensionError::Load {
            name,
            detail: registered.render(),
        });
    }

    let mut tools = Vec::new();
    let mut commands = Vec::new();
    let mut hooks = Vec::new();
    let mut readers = Vec::new();
    for registration in collector.registrations {
        match registration {
            Registration::Tool(tool) => tools.push(tool),
            Registration::Command(command) => commands.push(command),
            Registration::Hook(hook) => hooks.push(hook.hook),
            Registration::CatalogReader(reader) => readers.push(reader),
        }
    }

    Ok(LoadedExtension {
        name,
        runtime,
        declared: manifest.primitives.clone(),
        tools,
        commands,
        hooks,
        readers,
        provider: manifest.provider.clone(),
    })
}

fn compile_detail(error: &CompileError) -> String {
    error.to_string()
}

fn source_hash(manifest_text: &str, entry: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(manifest_text.as_bytes());
    hasher.update(entry.as_bytes());
    let hash = hasher.finalize();
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct RegisterCollector {
    kinds: Vec<Kind>,
    registrations: Vec<Registration>,
}

#[async_trait::async_trait]
impl EffectHandler for RegisterCollector {
    async fn handle(&mut self, primitive: &str, arguments: &Sexpr) -> Result<Sexpr, String> {
        if primitive != "register" {
            return Err(format!("unexpected primitive {primitive} during load"));
        }
        let registration = Registration::parse(arguments)?;
        if !self
            .kinds
            .iter()
            .any(|kind| kind.as_str() == registration.kind_name())
        {
            return Err(t!(
                REGISTRATION_UNDECLARED,
                name = "extension",
                kind = registration.kind_name()
            )
            .to_string());
        }
        self.registrations.push(registration);
        Ok(Sexpr::symbol("ok"))
    }
}
