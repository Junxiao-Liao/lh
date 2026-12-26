use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rust_i18n::t;

use crate::{
    configuration::ConfigurationKey,
    provider::{
        ModelResponse, ProviderError, ProviderErrorKind, ThinkingValue, ToolCall, complete_answer,
        keys::ThinkingKey,
    },
    session_debug_log::{CacheOutcome, DebugEventKind},
    store::TimestampMs,
    tools::{
        PathWriteKind, ToolCallContext,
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
        files::{self, FileText, PreparedWrite},
        interrupted_tool_result,
        results::ToolResult,
        strings::{BINARY_TARGET, PATH_FAILED, WHOLE_FILE_UNREAD},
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

impl Prepared {
    pub(super) fn as_write(&self) -> PreparedWrite<'_> {
        let creates_file = self.original.text.is_empty()
            && matches!(&self.target.payload, Payload::Patch(file) if file.create);
        PreparedWrite {
            path: &self.target.resolved,
            kind: if self.delete {
                PathWriteKind::Delete
            } else if creates_file {
                PathWriteKind::Create
            } else {
                PathWriteKind::Change
            },
            diff: self.diff(),
        }
    }

    pub(super) fn diff(&self) -> String {
        files::unified_diff(&self.target.display, &self.original.text, &self.new_text)
    }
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
        resolved.strip_prefix(&self.workspace_root).map_or_else(
            |_| resolved.display().to_string(),
            |relative| relative.display().to_string(),
        )
    }

    pub(super) async fn prepare(
        &self,
        call: &ToolCall,
        target: Target,
        context: &ToolCallContext<'_>,
    ) -> Result<Prepared, Box<ToolResult>> {
        let (original, revision) = self.load_text_target(call, &target).await?;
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
                self.apply_lazy(call, &target, &original, skeleton, context)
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
            Payload::Hashline(section) => self.apply_hashline(call, &target, &original, section)?,
        };
        Ok(Prepared {
            target,
            original,
            revision,
            new_text,
            delete,
        })
    }

    async fn load_text_target(
        &self,
        call: &ToolCall,
        target: &Target,
    ) -> Result<(FileText, String), Box<ToolResult>> {
        let stat = self.file_access.stat(&target.resolved).await;
        if let Some(problem) = stat
            .ok()
            .and_then(|stat| stat.why_not_a_file(&target.display))
        {
            return Err(self.rejection(call, target, problem));
        }
        let bytes = self
            .read_existing(&target.resolved)
            .await
            .map_err(|message| {
                Box::new(edit_result::failed(call, target.display.clone(), message))
            })?;
        let creating = matches!(&target.payload, Payload::Patch(file) if file.create);
        let bytes = match bytes {
            Some(bytes) => bytes,
            None if creating => Vec::new(),
            None => {
                return Err(self.rejection(
                    call,
                    target,
                    t!(EDIT_MISSING_FILE, path = target.display.as_str()).to_string(),
                ));
            }
        };
        if !matches!(files::sniff(&bytes), files::FileKind::Text) {
            return Err(self.rejection(
                call,
                target,
                t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
            ));
        }
        let Some(original) = files::normalize(&bytes) else {
            return Err(self.rejection(
                call,
                target,
                t!(BINARY_TARGET, path = target.display.as_str()).to_string(),
            ));
        };
        let revision = files::revision(&bytes);
        Ok((original, revision))
    }

    fn apply_hashline(
        &self,
        call: &ToolCall,
        target: &Target,
        original: &FileText,
        section: &hashline::Section,
    ) -> Result<String, Box<ToolResult>> {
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
            self.rejection(call, target, hashline::guard_message(&failure))
        })?;
        hashline::apply(&original.text, section).map_err(|error| {
            self.rejection(
                call,
                target,
                hashline::apply_message(&target.display, &error),
            )
        })
    }

    async fn apply_lazy(
        &self,
        call: &ToolCall,
        target: &Target,
        original: &FileText,
        skeleton: &str,
        context: &ToolCallContext<'_>,
    ) -> Result<String, Box<ToolResult>> {
        let config = self.configuration.get();
        let apply_effort = lazy::ApplyEffortKey::resolve(&config).map_or_else(
            || {
                if config.source(ThinkingKey::NAME).is_some() {
                    ThinkingKey::resolve(&config).as_f64()
                } else {
                    self.thinking
                }
            },
            ThinkingValue::as_f64,
        );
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
        let started = Instant::now();
        let answer = complete_answer(
            self.apply_provider.as_ref(),
            &request,
            &|_| {},
            context.cancel.clone(),
        )
        .await;
        self.record_apply_request(&apply_model, &answer, started.elapsed(), context.now);
        let response = answer.map_err(|error| {
            if error.kind == ProviderErrorKind::Cancelled {
                return Box::new(interrupted_tool_result(call, self.file_access.location()));
            }
            self.debug_log.record(
                context.now,
                DebugEventKind::Error {
                    operation: "edit_apply".to_owned(),
                    context: Some(target.display.clone()),
                    message: error.to_string(),
                },
            );
            Box::new(edit_result::failed(
                call,
                target.display.clone(),
                t!(EDIT_APPLY_FAILED, detail = error.to_string()).to_string(),
            ))
        })?;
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

    fn record_apply_request(
        &self,
        model: &str,
        answer: &Result<ModelResponse, ProviderError>,
        duration: Duration,
        now: TimestampMs,
    ) {
        let usage = answer.as_ref().ok().and_then(|response| response.usage);
        let (protocol, thinking_level) = match answer {
            Ok(response) => (&response.protocol, &response.thinking_level),
            Err(error) => (&error.protocol, &error.thinking_level),
        };
        self.debug_log.record(
            now,
            DebugEventKind::ProviderRequested {
                purpose: "apply".to_owned(),
                model: model.to_owned(),
                protocol: protocol.clone(),
                thinking_level: thinking_level.clone(),
                duration_ms: duration.as_millis() as u64,
                outcome: if answer.is_ok() {
                    "completed"
                } else {
                    "failed"
                }
                .to_owned(),
                uncached_input_tokens: usage.map(|u| u.uncached_input),
                cache_read_tokens: usage.map(|u| u.cache_read),
                cache_write_tokens: usage.map(|u| u.cache_write),
                output_tokens: usage.map(|u| u.output),
                reasoning_tokens: usage.and_then(|u| u.reasoning),
                cache_outcome: CacheOutcome::from_counts(
                    usage.is_some(),
                    usage.map(|u| u.cache_read),
                ),
                error_kind: answer
                    .as_ref()
                    .err()
                    .map(|error| format!("{:?}", error.kind).to_lowercase()),
            },
        );
    }

    fn rejection(&self, call: &ToolCall, target: &Target, message: String) -> Box<ToolResult> {
        Box::new(edit_result::rejected(call, target.display.clone(), message))
    }
}
