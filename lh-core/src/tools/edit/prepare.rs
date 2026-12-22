use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    configuration::ConfigurationKey,
    provider::{ThinkingValue, ToolCall, keys::ThinkingKey},
    session_debug_log::{CacheOutcome, DebugEventKind},
    store::TimestampMs,
    tools::{
        edit::{
            edit_arguments::EditArguments,
            edit_result,
            edit_tool::EditTool,
            exact::{self, Replacement},
            hashline, lazy, lazy_prompt,
            patch::{self, FilePatch},
            search_replace,
            strings::{EDIT_APPLY_EMPTY, EDIT_APPLY_FAILED, EDIT_MISSING_FILE, HASHLINE_PARSE},
        },
        files::{self, FileStat, FileText},
        results::ToolResult,
        strings::{BINARY_TARGET, IS_DIRECTORY, PATH_FAILED, SPECIAL_FILE, WHOLE_FILE_UNREAD},
    },
};

pub(super) enum Payload {
    Exact(Vec<Replacement>),
    Blocks(String),
    Skeleton(String),
    Patch(FilePatch),
    Hashline(hashline::Section),
}

pub(super) struct Target {
    pub(super) display: String,
    pub(super) resolved: PathBuf,
    pub(super) payload: Payload,
}

pub(super) struct Prepared {
    pub(super) target: Target,
    pub(super) original: FileText,
    pub(super) revision: String,
    pub(super) new_text: String,
    pub(super) delete: bool,
}

impl EditTool {
    pub(super) fn targets(&self, arguments: EditArguments) -> Result<Vec<Target>, String> {
        let mut targets = Vec::new();
        match arguments {
            EditArguments::Exact(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Exact(file.edits))?);
                }
            }
            EditArguments::SearchReplace(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Blocks(file.blocks))?);
                }
            }
            EditArguments::Lazy(files) => {
                for file in files {
                    targets.push(self.target(&file.path, Payload::Skeleton(file.skeleton))?);
                }
            }
            EditArguments::Patch(diff) => {
                let files = patch::parse(&diff).map_err(|error| error.message("diff"))?;
                for file in files {
                    targets.push(self.target(&file.path.clone(), Payload::Patch(file))?);
                }
            }
            EditArguments::Hashline(input) => {
                let patch = hashline::parse(&input).map_err(|error| {
                    t!(
                        HASHLINE_PARSE,
                        line = error.line,
                        detail = error.detail.as_str()
                    )
                    .to_string()
                })?;
                for section in patch.sections {
                    targets.push(self.target(&section.path.clone(), Payload::Hashline(section))?);
                }
            }
        }
        Ok(targets)
    }

    fn target(&self, raw: &str, payload: Payload) -> Result<Target, String> {
        let resolved = crate::tools::approval::resolve_path(&self.workspace_root, raw)
            .map_err(|_| t!(PATH_FAILED, path = raw).to_string())?;
        Ok(Target {
            display: self.display(&resolved),
            resolved,
            payload,
        })
    }

    fn display(&self, resolved: &Path) -> String {
        resolved
            .strip_prefix(&self.workspace_root)
            .map(|relative| relative.display().to_string())
            .unwrap_or_else(|_| resolved.display().to_string())
    }

    pub(super) async fn prepare(
        &self,
        call: &ToolCall,
        target: Target,
        now: TimestampMs,
    ) -> Result<Prepared, Box<ToolResult>> {
        if let Ok(stat) = self.file_access.stat(&target.resolved).await {
            let rejection = match &stat {
                FileStat::Directory => {
                    Some(t!(IS_DIRECTORY, path = target.display.as_str()).to_string())
                }
                FileStat::SpecialFile { kind } => Some(
                    t!(
                        SPECIAL_FILE,
                        path = target.display.as_str(),
                        kind = kind.as_str()
                    )
                    .to_string(),
                ),
                _ => None,
            };
            if let Some(message) = rejection {
                return Err(Box::new(edit_result::rejected(
                    call,
                    target.display.clone(),
                    message,
                )));
            }
        }
        let bytes = match self.read_existing(&target.resolved).await {
            Ok(bytes) => bytes,
            Err(message) => {
                return Err(Box::new(edit_result::failed(
                    call,
                    target.display.clone(),
                    message,
                )));
            }
        };
        let creating = matches!(&target.payload, Payload::Patch(file) if file.create);
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => {
                if creating {
                    Vec::new()
                } else {
                    return Err(Box::new(edit_result::rejected(
                        call,
                        target.display.clone(),
                        t!(EDIT_MISSING_FILE, path = target.display.as_str()).to_string(),
                    )));
                }
            }
        };
        if !matches!(files::sniff(&bytes), files::FileKind::Text) {
            return Err(Box::new(edit_result::rejected(
                call,
                target.display.clone(),
                t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
            )));
        }
        let original = match files::normalize(&bytes) {
            Some(original) => original,
            None => {
                return Err(Box::new(edit_result::rejected(
                    call,
                    target.display.clone(),
                    t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
                )));
            }
        };
        let revision = files::revision(&bytes);
        let whole_read = self.full_reads.revision(&target.resolved) == Some(revision.clone());
        let mut delete = false;
        let new_text = match &target.payload {
            Payload::Exact(replacements) => {
                exact::resolve(&original.text, replacements, whole_read).map_err(|error| {
                    self.rejection(call, &target, error.message(&target.display))
                })?
            }
            Payload::Blocks(blocks) => {
                let replacements = search_replace::parse_blocks(blocks)
                    .map_err(|error| self.rejection(call, &target, error.message()))?;
                exact::resolve(&original.text, &replacements, whole_read).map_err(|error| {
                    self.rejection(call, &target, error.message(&target.display))
                })?
            }
            Payload::Skeleton(skeleton) => {
                if !whole_read {
                    return Err(self.rejection(
                        call,
                        &target,
                        t!(WHOLE_FILE_UNREAD, path = target.display.as_str()).to_string(),
                    ));
                }
                self.apply_lazy(call, &target, &original, skeleton, now)
                    .await?
            }
            Payload::Patch(file) => {
                if file.delete {
                    delete = true;
                    String::new()
                } else {
                    patch::apply(&original.text, &file.hunks).map_err(|error| {
                        self.rejection(call, &target, error.message(&target.display))
                    })?
                }
            }
            Payload::Hashline(section) => {
                let live_tag = hashline::tag(&original.text);
                let snapshot = self.snapshots.head(&target.resolved);
                hashline::check(
                    &target.display,
                    snapshot.as_ref(),
                    section,
                    &original.text,
                    &live_tag,
                )
                .map_err(|failure| {
                    if let hashline::GuardFailure::Unseen { context, .. } = &failure
                        && let Some(snapshot) = &snapshot
                    {
                        let revealed: Vec<u64> = context
                            .lines()
                            .filter_map(|row| row.split(':').next()?.parse().ok())
                            .collect();
                        self.snapshots
                            .record_seen(&target.resolved, &snapshot.tag, &revealed);
                    }
                    self.rejection(call, &target, hashline::guard_message(&failure))
                })?;
                hashline::apply(&original.text, section).map_err(|error| {
                    self.rejection(
                        call,
                        &target,
                        hashline::apply_message(&target.display, &error),
                    )
                })?
            }
        };
        Ok(Prepared {
            target,
            original,
            revision,
            new_text,
            delete,
        })
    }

    async fn apply_lazy(
        &self,
        call: &ToolCall,
        target: &Target,
        original: &FileText,
        skeleton: &str,
        now: TimestampMs,
    ) -> Result<String, Box<ToolResult>> {
        let config = self.configuration.get();
        let apply_effort = lazy::ApplyEffortKey::resolve(&config)
            .map(ThinkingValue::as_f64)
            .unwrap_or_else(|| {
                if config.source(ThinkingKey::NAME).is_some() {
                    ThinkingKey::resolve(&config).as_f64()
                } else {
                    self.thinking
                }
            });
        let apply_model = self
            .apply_model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let request = lazy_prompt::request(
            &apply_model,
            &target.display,
            &original.text,
            skeleton,
            apply_effort,
        );
        let apply_start = std::time::Instant::now();
        let response = match self.apply_provider.complete(&request).await {
            Ok(response) => {
                let usage = response.usage;
                self.debug_log.record(
                    now,
                    DebugEventKind::ProviderRequested {
                        purpose: "apply".to_owned(),
                        model: apply_model.clone(),
                        protocol: response.protocol.clone(),
                        thinking_level: response.thinking_level.clone(),
                        duration_ms: apply_start.elapsed().as_millis() as u64,
                        outcome: "completed".to_owned(),
                        uncached_input_tokens: usage.map(|u| u.uncached_input),
                        cache_read_tokens: usage.map(|u| u.cache_read),
                        cache_write_tokens: usage.map(|u| u.cache_write),
                        output_tokens: usage.map(|u| u.output),
                        reasoning_tokens: usage.and_then(|u| u.reasoning),
                        cache_outcome: CacheOutcome::from_counts(
                            usage.is_some(),
                            usage.map(|u| u.cache_read),
                        ),
                        error_kind: None,
                    },
                );
                response
            }
            Err(error) => {
                self.debug_log.record(
                    now,
                    DebugEventKind::ProviderRequested {
                        purpose: "apply".to_owned(),
                        model: apply_model.clone(),
                        protocol: error.protocol.clone(),
                        thinking_level: error.thinking_level.clone(),
                        duration_ms: apply_start.elapsed().as_millis() as u64,
                        outcome: "failed".to_owned(),
                        uncached_input_tokens: None,
                        cache_read_tokens: None,
                        cache_write_tokens: None,
                        output_tokens: None,
                        reasoning_tokens: None,
                        cache_outcome: CacheOutcome::Unavailable,
                        error_kind: Some(format!("{:?}", error.kind).to_lowercase()),
                    },
                );
                self.debug_log.record(
                    now,
                    DebugEventKind::Error {
                        operation: "edit_apply".to_owned(),
                        context: Some(target.display.clone()),
                        message: error.to_string(),
                    },
                );
                return Err(Box::new(edit_result::failed(
                    call,
                    target.display.clone(),
                    t!(EDIT_APPLY_FAILED, detail = error.to_string()).to_string(),
                )));
            }
        };
        let merged = response.text.and_then(|text| lazy::merged_content(&text));
        match merged {
            Some(text) => Ok(text.replace("\r\n", "\n")),
            None => Err(Box::new(edit_result::failed(
                call,
                target.display.clone(),
                t!(EDIT_APPLY_EMPTY).to_string(),
            ))),
        }
    }

    fn rejection(&self, call: &ToolCall, target: &Target, message: String) -> Box<ToolResult> {
        Box::new(edit_result::rejected(call, target.display.clone(), message))
    }
}
