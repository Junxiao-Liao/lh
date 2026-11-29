use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use serde_json::{Map, Value, json};

use crate::{
    extensions::{
        install::{
            InstallScope, InstallStore, copy_extension, diff_extension, list_extensions,
            locate_extension, revert_extension, scope_directory, scope_overrides_directory,
            sync_extensions, validate_extension_name, verify_extension_directory,
        },
        manifest::{self, TrustStore},
    },
    provider::ToolCall,
    tools::{
        Action, Decision, DEFAULT_OUTPUT_LIMITS, EffectOutcome, EgressAction, ExecutionLocation,
        ExecutionOutcome, PathWriteAction, Tool, ToolCallContext, ToolResult, bound_head,
    },
};

pub struct ExtensionManagerTool {
    workspace_root: PathBuf,
    home: PathBuf,
    user_store: InstallStore,
    project_store: InstallStore,
    trust_store: TrustStore,
}

impl ExtensionManagerTool {
    pub fn new(
        workspace_root: PathBuf,
        home: PathBuf,
        user_store: InstallStore,
        project_store: InstallStore,
        trust_store: TrustStore,
    ) -> Self {
        Self {
            workspace_root,
            home,
            user_store,
            project_store,
            trust_store,
        }
    }

    fn store_for(&self, scope: InstallScope) -> &InstallStore {
        match scope {
            InstallScope::User => &self.user_store,
            InstallScope::Project => &self.project_store,
        }
    }
}

#[async_trait::async_trait]
impl Tool for ExtensionManagerTool {
    fn name(&self) -> &str {
        "extension"
    }

    fn description(&self) -> &str {
        "Manage lh Lua extensions: list, inspect, create, copy (to editable override or new-name fork), diff, revert, sync from upstream provenance, and dry-load verify with file:line diagnostics. Load the extension-authoring skill before creating or editing extensions."
    }

    fn input_schema(&self) -> Value {
        #[cfg(feature = "sandbox")]
        let actions = json!([
            "list",
            "inspect",
            "create",
            "copy",
            "diff",
            "revert",
            "sync",
            "verify",
            "read_file",
            "write_file"
        ]);
        #[cfg(not(feature = "sandbox"))]
        let actions = json!([
            "list",
            "inspect",
            "create",
            "copy",
            "diff",
            "revert",
            "sync",
            "verify"
        ]);

        let mut properties = Map::new();
        properties.insert(
            "action".to_owned(),
            json!({
                "type": "string",
                "enum": actions,
                "description": "Operation to perform on lh extensions."
            }),
        );
        properties.insert(
            "name".to_owned(),
            json!({
                "type": "string",
                "description": "Extension name (required for inspect, create, copy, diff, revert; optional for sync and verify)."
            }),
        );
        properties.insert(
            "scope".to_owned(),
            json!({
                "type": "string",
                "enum": ["user", "project"],
                "description": "Extension scope: user (~/.local/share/lh/) or project (.agents/). Defaults to user for writes."
            }),
        );
        properties.insert(
            "as_name".to_owned(),
            json!({
                "type": "string",
                "description": "Optional new extension name for copy to fork under a new name instead of creating a same-name override."
            }),
        );
        properties.insert(
            "path".to_owned(),
            json!({
                "type": "string",
                "description": "Optional explicit extension directory path for verify."
            }),
        );
        properties.insert(
            "manifest".to_owned(),
            json!({
                "type": "string",
                "description": "Full TOML contents of extension.toml for create."
            }),
        );
        properties.insert(
            "entry_content".to_owned(),
            json!({
                "type": "string",
                "description": "Full Lua source contents for the manifest's entry file in create (required when the manifest sets entry; omitted for TOML-only extensions)."
            }),
        );
        properties.insert(
            "files".to_owned(),
            json!({
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Optional map of extra relative file paths to UTF-8 contents for create."
            }),
        );
        #[cfg(feature = "sandbox")]
        {
            properties.insert(
                "file".to_owned(),
                json!({
                    "type": "string",
                    "description": "Relative file path inside the extension directory (VM build read_file/write_file)."
                }),
            );
            properties.insert(
                "content".to_owned(),
                json!({
                    "type": "string",
                    "description": "Full UTF-8 file contents to write (VM build write_file)."
                }),
            );
        }

        json!({
            "type": "object",
            "properties": properties,
            "required": ["action"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let parsed: Value = match serde_json::from_str(&call.arguments) {
            Ok(value) => value,
            Err(error) => return rejected(call, format!("invalid JSON arguments: {error}")),
        };
        let Some(args) = parsed.as_object() else {
            return rejected(call, "arguments must be a JSON object".to_owned());
        };
        let Some(action) = args.get("action").and_then(Value::as_str) else {
            return rejected(call, "missing required string field action".to_owned());
        };

        match action {
            "list" => self.handle_list(call).await,
            "inspect" => self.handle_inspect(call, args).await,
            "create" => self.handle_create(call, args, context).await,
            "copy" => self.handle_copy(call, args, context).await,
            "diff" => self.handle_diff(call, args),
            "revert" => self.handle_revert(call, args, context).await,
            "sync" => self.handle_sync(call, args, context).await,
            "verify" => self.handle_verify(call, args).await,
            #[cfg(feature = "sandbox")]
            "read_file" => self.handle_vm_read(call, args, context).await,
            #[cfg(feature = "sandbox")]
            "write_file" => self.handle_vm_write(call, args, context).await,
            other => rejected(call, format!("unknown extension action {other}")),
        }
    }
}

impl ExtensionManagerTool {
    async fn handle_list(&self, call: &ToolCall) -> ToolResult {
        let listed = match list_extensions(
            &self.workspace_root,
            &self.home,
            &self.user_store,
            &self.project_store,
            &self.trust_store,
        )
        .await
        {
            Ok(listed) => listed,
            Err(error) => return failed(call, error.to_string(), EffectOutcome::None),
        };
        if listed.is_empty() {
            return completed(call, "no extensions installed".to_owned(), EffectOutcome::None);
        }
        let mut lines = Vec::new();
        for entry in listed {
            let mut tags = vec![entry.scope.as_str().to_owned()];
            if entry.is_override {
                tags.push("override".to_owned());
            }
            if let Some(winner) = &entry.shadowed_by {
                tags.push(format!("shadowed by {winner}"));
            }
            if let Some(trusted) = entry.trusted {
                tags.push(if trusted { "trusted" } else { "untrusted" }.to_owned());
            }
            let version = entry.version.as_deref().unwrap_or("?");
            let mut line = format!(
                "- {} {} [{}] {}",
                entry.name,
                version,
                tags.join(", "),
                entry.directory.display()
            );
            if let Some(record) = &entry.provenance {
                line.push_str(&format!(" (source: {})", record.source_spec));
            }
            if let Some(err) = &entry.manifest_error {
                line.push_str(&format!(" (invalid manifest: {err})"));
            }
            lines.push(line);
        }
        completed(call, lines.join("\n"), EffectOutcome::None)
    }

    async fn handle_inspect(&self, call: &ToolCall, args: &Map<String, Value>) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "inspect requires a non-empty name".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        let Some((directory, resolved_scope, is_override)) =
            locate_extension(&self.workspace_root, &self.home, &name, scope)
        else {
            return rejected(call, format!("extension {name} was not found"));
        };
        let manifest_path = directory.join("extension.toml");
        let manifest_text = match fs::read_to_string(&manifest_path) {
            Ok(text) => text,
            Err(error) => {
                return failed(
                    call,
                    format!("failed to read {}: {error}", manifest_path.display()),
                    EffectOutcome::None,
                );
            }
        };
        let provenance = self
            .store_for(resolved_scope)
            .find_by_name_or_source(&name)
            .await
            .ok()
            .flatten();
        let files = collect_relative_file_names(&directory);
        let mut lines = vec![
            format!("name: {name}"),
            format!("scope: {}", resolved_scope.as_str()),
            format!("override: {is_override}"),
            format!("directory: {}", directory.display()),
        ];
        if let Some(record) = provenance {
            lines.push(format!("source: {}", record.source_spec));
            if let Some(commit) = record.git_commit {
                lines.push(format!("commit: {commit}"));
            }
        }
        lines.push(format!("files: {}", files.join(", ")));
        lines.push(String::new());
        lines.push("--- extension.toml ---".to_owned());
        lines.push(manifest_text);
        completed(call, lines.join("\n"), EffectOutcome::None)
    }

    async fn handle_create(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(raw_name) = optional_non_empty(args, "name") else {
            return rejected(call, "create requires a non-empty name".to_owned());
        };
        let name = match validate_extension_name(&raw_name) {
            Ok(name) => name,
            Err(error) => return rejected(call, error.to_string()),
        };
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        let Some(manifest_text) = args.get("manifest").and_then(Value::as_str) else {
            return rejected(call, "create requires manifest (extension.toml text)".to_owned());
        };
        let parsed_manifest = match manifest::parse(manifest_text) {
            Ok(parsed) => parsed,
            Err(error) => return rejected(call, format!("invalid manifest: {error}")),
        };
        if parsed_manifest.name != name {
            return rejected(
                call,
                format!(
                    "manifest name {} does not match requested name {name}",
                    parsed_manifest.name
                ),
            );
        }
        if scope == InstallScope::Project && parsed_manifest.provider.is_some() {
            return rejected(
                call,
                format!("project extension {name} may not declare a provider"),
            );
        }
        let entry_to_write = match &parsed_manifest.entry {
            Some(entry_rel) => {
                let Some(entry_content) = args.get("entry_content").and_then(Value::as_str) else {
                    return rejected(
                        call,
                        "create requires entry_content (Lua source text) when manifest sets entry"
                            .to_owned(),
                    );
                };
                if let Err(message) = validate_relative_path(entry_rel) {
                    return rejected(call, message);
                }
                Some((entry_rel.as_str(), entry_content))
            }
            None => {
                if let Some(val) = args.get("entry_content")
                    && !val.is_null()
                    && val.as_str().is_none_or(|text| !text.is_empty())
                {
                    return rejected(
                        call,
                        "entry_content must be omitted for TOML-only extensions without entry"
                            .to_owned(),
                    );
                }
                None
            }
        };
        let mut extra_files: Vec<(String, String)> = Vec::new();
        if let Some(files_val) = args.get("files") {
            let Some(map) = files_val.as_object() else {
                return rejected(call, "files must be an object mapping path to text".to_owned());
            };
            for (rel, val) in map {
                let Some(text) = val.as_str() else {
                    return rejected(call, format!("files[{rel}] must be a string"));
                };
                if let Err(message) = validate_relative_path(rel) {
                    return rejected(call, message);
                }
                extra_files.push((rel.clone(), text.to_owned()));
            }
        }

        let target_root = scope_directory(&self.workspace_root, &self.home, scope);
        let target_dir = target_root.join(&name);
        if target_dir.exists() {
            return rejected(
                call,
                format!(
                    "extension {name} already exists at {}; use copy to create an editable override or edit its files directly",
                    target_dir.display()
                ),
            );
        }

        let action = Action::PathWrite(PathWriteAction {
            path: target_dir.clone(),
            location: ExecutionLocation::Host,
        });
        if let Decision::Denied { reason } = context
            .approval
            .authorize(&action, context.call_entry, context.now)
            .await
        {
            return rejected(call, format!("create denied: {reason}"));
        }

        if let Err(error) = fs::create_dir_all(&target_root) {
            return failed(
                call,
                format!("failed to create {}: {error}", target_root.display()),
                EffectOutcome::None,
            );
        }
        let staging = target_root.join(format!(
            ".staging-create-{}-{}",
            std::process::id(),
            context.now.0
        ));
        let write_result = (|| -> Result<(), String> {
            fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
            fs::write(staging.join("extension.toml"), manifest_text).map_err(|e| e.to_string())?;
            if let Some((entry_rel, entry_content)) = entry_to_write {
                let entry_path = staging.join(entry_rel);
                if let Some(parent) = entry_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(&entry_path, entry_content).map_err(|e| e.to_string())?;
            }
            for (rel, text) in &extra_files {
                let path = staging.join(rel);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(&path, text).map_err(|e| e.to_string())?;
            }
            fs::rename(&staging, &target_dir).map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_dir_all(&staging);
            return failed(
                call,
                format!("failed to create extension {name}: {error}"),
                EffectOutcome::None,
            );
        }
        completed(
            call,
            format!(
                "created extension {name} ({}) at {}; run action \"verify\" to dry-load and validate it",
                scope.as_str(),
                target_dir.display()
            ),
            EffectOutcome::Committed,
        )
    }

    async fn handle_copy(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "copy requires a non-empty name".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        let as_name = optional_non_empty(args, "as_name");
        let target_path = if let Some(new_name) = &as_name {
            scope_directory(&self.workspace_root, &self.home, scope).join(new_name)
        } else {
            scope_overrides_directory(&self.workspace_root, &self.home, scope).join(&name)
        };

        let action = Action::PathWrite(PathWriteAction {
            path: target_path,
            location: ExecutionLocation::Host,
        });
        if let Decision::Denied { reason } = context
            .approval
            .authorize(&action, context.call_entry, context.now)
            .await
        {
            return rejected(call, format!("copy denied: {reason}"));
        }

        match copy_extension(
            &self.workspace_root,
            &self.home,
            scope,
            &name,
            as_name.as_deref(),
        ) {
            Ok(result) => {
                let kind = if result.is_override {
                    "editable override"
                } else {
                    "fork"
                };
                completed(
                    call,
                    format!(
                        "created {kind} {} ({}) from {} at {}",
                        result.name,
                        result.scope.as_str(),
                        result.source_name,
                        result.directory.display()
                    ),
                    EffectOutcome::Committed,
                )
            }
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    fn handle_diff(&self, call: &ToolCall, args: &Map<String, Value>) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "diff requires a non-empty name".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        match diff_extension(&self.workspace_root, &self.home, scope, &name) {
            Ok(diff) if diff.is_empty() => {
                completed(call, "no differences between override and upstream".to_owned(), EffectOutcome::None)
            }
            Ok(diff) => completed(call, diff, EffectOutcome::None),
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    async fn handle_revert(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "revert requires a non-empty name".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        let target_path =
            scope_overrides_directory(&self.workspace_root, &self.home, scope).join(&name);
        let action = Action::PathWrite(PathWriteAction {
            path: target_path,
            location: ExecutionLocation::Host,
        });
        if let Decision::Denied { reason } = context
            .approval
            .authorize(&action, context.call_entry, context.now)
            .await
        {
            return rejected(call, format!("revert denied: {reason}"));
        }
        match revert_extension(
            &self.workspace_root,
            &self.home,
            scope,
            &name,
            &self.trust_store,
        )
        .await
        {
            Ok(reverted) => completed(
                call,
                format!("reverted override for {reverted} ({})", scope.as_str()),
                EffectOutcome::Committed,
            ),
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    async fn handle_sync(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let name = optional_non_empty(args, "name");
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        let store = self.store_for(scope);
        let records = match &name {
            Some(target) => match store.find_by_name_or_source(target).await {
                Ok(Some(record)) => vec![record],
                Ok(None) => {
                    return failed(
                        call,
                        format!(
                            "extension {target} in {} scope has no recorded install source to sync",
                            scope.as_str()
                        ),
                        EffectOutcome::None,
                    );
                }
                Err(error) => return failed(call, error.to_string(), EffectOutcome::None),
            },
            None => match store.list().await {
                Ok(records) => records,
                Err(error) => return failed(call, error.to_string(), EffectOutcome::None),
            },
        };
        if records.is_empty() {
            return completed(
                call,
                format!("no installed extensions with provenance to sync in {} scope", scope.as_str()),
                EffectOutcome::None,
            );
        }
        for record in &records {
            if let Some(repo) = &record.git_repo
                && !repo.starts_with("file://")
            {
                let host = extract_host(repo);
                if let Some(host) = host {
                    let egress = Action::Egress(EgressAction {
                        host,
                        location: ExecutionLocation::Host,
                    });
                    if let Decision::Denied { reason } = context
                        .approval
                        .authorize(&egress, context.call_entry, context.now)
                        .await
                    {
                        return rejected(call, format!("sync denied: {reason}"));
                    }
                }
            }
        }
        let target_dir = scope_directory(&self.workspace_root, &self.home, scope);
        let write_action = Action::PathWrite(PathWriteAction {
            path: target_dir,
            location: ExecutionLocation::Host,
        });
        if let Decision::Denied { reason } = context
            .approval
            .authorize(&write_action, context.call_entry, context.now)
            .await
        {
            return rejected(call, format!("sync denied: {reason}"));
        }
        match sync_extensions(
            &self.workspace_root,
            &self.home,
            scope,
            name.as_deref(),
            store,
            context.now,
        )
        .await
        {
            Ok(entries) => {
                let lines: Vec<String> = entries
                    .into_iter()
                    .map(|entry| {
                        let status = if entry.changed { "updated" } else { "up to date" };
                        let mut line = format!(
                            "- {} ({}): {} [{}]",
                            entry.name,
                            entry.scope.as_str(),
                            status,
                            entry.source_spec
                        );
                        if entry.has_override {
                            line.push_str(" (active local override kept; run diff to inspect upstream changes)");
                        }
                        line
                    })
                    .collect();
                completed(call, lines.join("\n"), EffectOutcome::Committed)
            }
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    async fn handle_verify(&self, call: &ToolCall, args: &Map<String, Value>) -> ToolResult {
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        let (directory, is_project) = if let Some(raw_path) = optional_non_empty(args, "path") {
            let path = PathBuf::from(&raw_path);
            let resolved = if path.is_absolute() {
                path
            } else {
                self.workspace_root.join(path)
            };
            let is_project = scope == Some(InstallScope::Project)
                || resolved.starts_with(self.workspace_root.join(".agents"));
            (resolved, is_project)
        } else if let Some(name) = optional_non_empty(args, "name") {
            match locate_extension(&self.workspace_root, &self.home, &name, scope) {
                Some((dir, resolved_scope, _)) => (dir, resolved_scope == InstallScope::Project),
                None => return rejected(call, format!("extension {name} was not found")),
            }
        } else {
            return rejected(call, "verify requires name or path".to_owned());
        };

        match verify_extension_directory(&directory, is_project).await {
            Ok(report) => {
                let mut lines = vec![
                    format!("verified {} {}", report.name, report.version),
                    format!("directory: {}", report.directory.display()),
                    format!("primitives: {:?}", report.primitives),
                    format!("kinds: {:?}", report.kinds),
                ];
                if !report.tools.is_empty() {
                    lines.push(format!("tools: {}", report.tools.join(", ")));
                }
                if !report.commands.is_empty() {
                    lines.push(format!("commands: {}", report.commands.join(", ")));
                }
                if !report.hooks.is_empty() {
                    lines.push(format!("hooks: {}", report.hooks.join(", ")));
                }
                if !report.catalog_readers.is_empty() {
                    lines.push(format!(
                        "catalog_readers: {}",
                        report.catalog_readers.join(", ")
                    ));
                }
                if let Some(provider_id) = report.provider_id {
                    lines.push(format!("provider: {provider_id}"));
                }
                if !report.config_keys.is_empty() {
                    lines.push(format!("config_keys: {}", report.config_keys.join(", ")));
                }
                if !report.secrets.is_empty() {
                    lines.push(format!("secrets: {}", report.secrets.join(", ")));
                }
                completed(call, lines.join("\n"), EffectOutcome::None)
            }
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    #[cfg(feature = "sandbox")]
    async fn handle_vm_read(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "read_file requires a non-empty name".to_owned());
        };
        let Some(file) = optional_non_empty(args, "file") else {
            return rejected(call, "read_file requires a non-empty file".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        match super::vm::read_extension_file(
            &self.workspace_root,
            &self.home,
            &name,
            &file,
            scope,
            context,
        )
        .await
        {
            Ok(text) => completed(call, text, EffectOutcome::None),
            Err(message) => failed(call, message, EffectOutcome::None),
        }
    }

    #[cfg(feature = "sandbox")]
    async fn handle_vm_write(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "write_file requires a non-empty name".to_owned());
        };
        let Some(file) = optional_non_empty(args, "file") else {
            return rejected(call, "write_file requires a non-empty file".to_owned());
        };
        let Some(content) = args.get("content").and_then(Value::as_str) else {
            return rejected(call, "write_file requires string content".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        match super::vm::write_extension_file(
            &self.workspace_root,
            &self.home,
            &name,
            &file,
            content,
            scope,
            &self.user_store,
            &self.project_store,
            context,
        )
        .await
        {
            Ok(message) => completed(call, message, EffectOutcome::Committed),
            Err(message) => failed(call, message, EffectOutcome::None),
        }
    }
}

fn optional_non_empty(args: &Map<String, Value>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn parse_optional_scope(args: &Map<String, Value>) -> Result<Option<InstallScope>, String> {
    match args.get("scope") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "user" => Ok(Some(InstallScope::User)),
            "project" | "local" => Ok(Some(InstallScope::Project)),
            other => Err(format!("invalid scope {other}: expected user or project")),
        },
        Some(_) => Err("scope must be a string (user or project)".to_owned()),
    }
}

fn validate_relative_path(relative: &str) -> Result<(), String> {
    let trimmed = relative.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("file path must not be empty".to_owned());
    }
    let path = Path::new(trimmed);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("file path {trimmed} escapes the extension directory"));
    }
    Ok(())
}

fn collect_relative_file_names(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    collect_files_inner(root, root, &mut out);
    out.sort();
    out
}

fn collect_files_inner(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.is_dir() {
            collect_files_inner(root, &path, out);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn extract_host(repo: &str) -> Option<String> {
    if let Some(after_at) = repo.strip_prefix("git@") {
        let (host, _) = after_at.split_once(':')?;
        return (!host.is_empty()).then(|| host.to_owned());
    }
    url::Url::parse(repo)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
}

fn completed(call: &ToolCall, text: String, effect: EffectOutcome) -> ToolResult {
    let bounded = bound_head(&text, &DEFAULT_OUTPUT_LIMITS);
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: effect,
        termination: None,
        exit_code: None,
        bounded_output: bounded.text,
        omission: bounded.omission,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

fn rejected(call: &ToolCall, message: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

fn failed(call: &ToolCall, message: String, effect: EffectOutcome) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Failed,
        effect_outcome: effect,
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}
