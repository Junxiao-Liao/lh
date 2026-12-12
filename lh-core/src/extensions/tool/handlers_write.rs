use std::fs;

use serde_json::{Map, Value};

use crate::{
    extensions::{
        install::{
            InstallScope, copy_extension, revert_extension, scope_directory,
            scope_overrides_directory, sync_extensions, validate_extension_name,
        },
        manifest,
    },
    provider::ToolCall,
    tools::{
        Action, Decision, EffectOutcome, EgressAction, ExecutionLocation, PathWriteAction,
        ToolCallContext, ToolResult,
    },
};

use super::{
    args::{optional_non_empty, parse_extra_files, parse_optional_scope, validate_relative_path},
    manager_tool::{ExtensionManagerTool, completed, failed, rejected},
};

impl ExtensionManagerTool {
    pub(super) async fn handle_create(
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
            return rejected(
                call,
                "create requires manifest (extension.toml text)".to_owned(),
            );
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
        let extra_files = match parse_extra_files(args) {
            Ok(files) => files,
            Err(message) => return rejected(call, message),
        };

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

    pub(super) async fn handle_copy(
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

    pub(super) async fn handle_revert(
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

    pub(super) async fn handle_sync(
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
                format!(
                    "no installed extensions with provenance to sync in {} scope",
                    scope.as_str()
                ),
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
                        command: Some(format!("git sync {repo}")),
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
                        let status = if entry.changed {
                            "updated"
                        } else {
                            "up to date"
                        };
                        let mut line = format!(
                            "- {} ({}): {} [{}]",
                            entry.name,
                            entry.scope.as_str(),
                            status,
                            entry.source_spec
                        );
                        if entry.has_override {
                            line.push_str(
                                " (active local override kept; run diff to inspect upstream changes)",
                            );
                        }
                        line
                    })
                    .collect();
                completed(call, lines.join("\n"), EffectOutcome::Committed)
            }
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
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
