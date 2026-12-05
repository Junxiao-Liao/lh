use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::{
    extensions::install::{
        InstallScope, diff_extension, list_extensions, locate_extension, verify_extension_directory,
    },
    provider::ToolCall,
    tools::{EffectOutcome, ToolResult},
};

use super::{
    args::{optional_non_empty, parse_optional_scope},
    manager_tool::{ExtensionManagerTool, completed, failed, rejected},
};

impl ExtensionManagerTool {
    pub(super) async fn handle_list(&self, call: &ToolCall) -> ToolResult {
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
            return completed(
                call,
                "no extensions installed".to_owned(),
                EffectOutcome::None,
            );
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

    pub(super) async fn handle_inspect(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
    ) -> ToolResult {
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

    pub(super) fn handle_diff(&self, call: &ToolCall, args: &Map<String, Value>) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "diff requires a non-empty name".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(Some(scope)) => scope,
            Ok(None) => InstallScope::User,
            Err(message) => return rejected(call, message),
        };
        match diff_extension(&self.workspace_root, &self.home, scope, &name) {
            Ok(diff) if diff.is_empty() => completed(
                call,
                "no differences between override and upstream".to_owned(),
                EffectOutcome::None,
            ),
            Ok(diff) => completed(call, diff, EffectOutcome::None),
            Err(error) => failed(call, error.to_string(), EffectOutcome::None),
        }
    }

    pub(super) async fn handle_verify(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
    ) -> ToolResult {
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
