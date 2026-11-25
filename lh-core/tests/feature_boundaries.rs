//! The feature-boundary matrix. A feature reaches another feature only
//! through a capability the composition root hands it, the owner's store API,
//! or a published contract type — never through internals. Each feature owns
//! its data types and error; a type imported by two features stays with its
//! owner and is listed in `CONTRACTS`, not centralized into `store`. `store`
//! and `project_state` are the shared foundation; `bootstrap` is the only
//! module allowed to import every feature. `ALLOWED` lists capabilities and
//! store APIs, `CONTRACTS` lists published contract types; any import not
//! listed fails this check. Unit-test modules are exempt: they are not
//! production edges.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[(&str, &str, &str)] = &[
    ("input_admission", "entry_tree", "EntryTree"),
    ("input_admission", "entry_tree", "MessageEntry"),
    ("input_admission", "entry_tree", "append_in_tx"),
    ("request_construction", "entry_tree", "EntryTree"),
    ("request_construction", "entry_tree", "entry_text"),
    ("request_construction", "tools", "OutputFiles"),
    ("request_construction", "tools", "payload_tool_call"),
    ("request_construction", "tools", "payload_tool_result"),
    ("request_construction", "tools", "render_tool_result"),
    ("session", "entry_tree", "EntryTree"),
    ("session", "entry_tree", "MessageEntry"),
    ("session", "entry_tree", "create_in_tx"),
    ("session", "entry_tree", "register"),
    ("session", "entry_tree", "text_payload"),
    ("session", "configuration", "SharedConfiguration"),
    ("session", "extensions", "EffectDispatcher"),
    ("session", "extensions", "ExtensionManagerTool"),
    ("session", "extensions", "ExtensionTool"),
    ("session", "extensions", "HookKind"),
    ("session", "extensions", "LoadedExtension"),
    ("session", "extensions", "LoadedExtensions"),
    ("session", "extensions", "TrustDecider"),
    ("session", "skills", "SkillCatalog"),
    ("session", "skills", "SkillTool"),
    ("session", "skills", "discover"),
    ("session", "skills", "discover as discover_skills"),
    ("session", "skills", "skills"),
    ("skills", "tools", "EffectOutcome"),
    ("skills", "tools", "ExecutionLocation"),
    ("skills", "tools", "ExecutionOutcome"),
    ("skills", "tools", "Tool"),
    ("skills", "tools", "ToolCallContext"),
    ("skills", "tools", "ToolResult"),
    ("session", "input_admission", "ClaimedInput"),
    ("session", "input_admission", "DurableInput"),
    ("session", "input_admission", "InputAdmission"),
    ("session", "input_admission", "InputAdmissionError"),
    ("session", "provider", "Provider"),
    ("session", "project_memory", "ProjectMemory"),
    ("session", "request_construction", "build"),
    ("session", "session_events", "EventSink"),
    ("session", "session_events", "SessionEvent"),
    ("session", "session_events", "ToolOutcome"),
    ("session", "session_events", "ToolProgress"),
    ("session", "session_debug_log", "SessionDebugLog"),
    ("session_debug_log", "configuration", "Configuration"),
    ("session_debug_log", "configuration", "ConfigurationKey"),
    ("session_debug_log", "configuration", "KeyEntry"),
    ("session_debug_log", "configuration", "SharedConfiguration"),
    ("tools", "session_debug_log", "SessionDebugLog"),
    ("sandbox", "session_debug_log", "SessionDebugLog"),
    ("sandbox", "tools", "current_timestamp"),
    ("session", "session_plan", "PlanWriter"),
    ("session", "session_plan", "SessionPlan"),
    ("session", "tools", "Answerer"),
    ("session", "tools", "ApprovalGate"),
    ("session", "tools", "ApprovalMode"),
    ("session", "tools", "Approver"),
    ("session", "tools", "AskTool"),
    ("session", "tools", "BashExecutor"),
    ("session", "tools", "BashTool"),
    ("session", "tools", "FileAccess"),
    ("session", "tools", "HostBashExecutor"),
    ("session", "tools", "HostFileAccess"),
    ("session", "tools", "EditSnapshots"),
    ("session", "tools", "EditTool"),
    ("session", "tools", "EffectOutcome"),
    ("session", "tools", "ExecutionOutcome"),
    ("session", "tools", "FullReads"),
    ("session", "tools", "OutputFiles"),
    ("session", "tools", "OutputRecorder"),
    ("session", "tools", "PathWriteLocks"),
    ("session", "tools", "PlanTool"),
    ("session", "tools", "ProjectGrantStore"),
    ("session", "tools", "QuestionAsker"),
    ("session", "tools", "ReadTool"),
    ("session", "tools", "Reviewer"),
    ("session", "tools", "SessionGrants"),
    ("session", "tools", "Tool"),
    ("session", "tools", "ToolCallContext"),
    ("session", "tools", "ToolRegistry"),
    ("session", "tools", "ToolResult"),
    ("session", "tools", "TaskRegistry"),
    ("session", "tools", "UnavailableAsker"),
    ("session", "tools", "WriteTool"),
    ("session", "tools", "lost_tool_result"),
    ("session", "tools", "MemoryTool"),
    ("session", "tools", "payload_tool_call"),
    ("session", "tools", "payload_tool_result"),
    ("session", "tools", "tool_call_payload"),
    ("session", "tools", "tool_result_payload"),
    ("extensions", "configuration", "KeyEntry"),
    ("extensions", "configuration", "SharedConfiguration"),
    ("extensions", "provider", "CredentialStore"),
    ("extensions", "tools", "Action"),
    ("extensions", "tools", "Approver"),
    ("extensions", "tools", "CommandAction"),
    ("extensions", "tools", "CommandEnvironment"),
    ("extensions", "tools", "DEFAULT_OUTPUT_LIMITS"),
    ("extensions", "tools", "DEFAULT_TIMEOUT_SECONDS"),
    ("extensions", "tools", "Decision"),
    ("extensions", "tools", "EffectOutcome"),
    ("extensions", "tools", "EgressAction"),
    ("extensions", "tools", "ExecutionOutcome"),
    ("extensions", "tools", "OutputFileId"),
    ("extensions", "tools", "OutputRecorder"),
    ("extensions", "tools", "OutputSpool"),
    ("extensions", "tools", "PathReadAction"),
    ("extensions", "tools", "PathWriteAction"),
    ("extensions", "tools", "PathWriteLocks"),
    ("extensions", "tools", "RawExit"),
    ("extensions", "tools", "Tool"),
    ("extensions", "tools", "ToolCallContext"),
    ("extensions", "tools", "ToolResult"),
    ("extensions", "tools", "ToolRole"),
    ("extensions", "tools", "bound_head"),
    ("extensions", "tools", "run_command"),
    ("extensions", "tools", "save_spool"),
    ("extensions", "session_events", "ToolProgress"),
    ("session", "agents", "BUILTIN_BACKEND"),
    ("session", "agents", "BackendName"),
    ("session", "agents", "BackendResolutionError"),
    ("session", "agents", "DelegationBackend"),
    ("session", "agents", "ResolvedTarget"),
    ("session", "agents", "SubagentsBackendKey"),
    ("session", "agents", "default_backend_name"),
    ("session", "agents", "external"),
    ("session", "agents", "parent_catalog"),
    ("session", "agents", "resolve_named_backend"),
    ("session", "agents", "resolve_target"),
    ("session", "agents", "SpawnApprover"),
    ("session", "agents", "SubtaskReport"),
    ("session", "agents", "subtask_report_payload"),
    ("session", "configuration", "ConfigurationKey"),
    ("session", "provider", "ModelReference"),
    ("workflows", "agents", "BackendName"),
    ("workflows", "agents", "BackendResolutionError"),
    ("workflows", "agents", "ResolvedTarget"),
    ("workflows", "agents", "SubagentsBackendKey"),
    ("workflows", "agents", "default_backend_name"),
    ("workflows", "agents", "resolve_target"),
    ("workflows", "agents", "resolve_with_default"),
    ("workflows", "lua", "from_lua"),
    ("workflows", "lua", "sandboxed_state"),
    ("workflows", "lua", "to_lua"),
    ("workflows", "tools", "DEFAULT_OUTPUT_LIMITS"),
    ("workflows", "tools", "bound_head"),
    ("session", "workflows", "WorkflowStore"),
    ("session", "workflows", "WorkflowTool"),
    ("research", "configuration", "Configuration"),
    ("research", "configuration", "ConfigurationKey"),
    ("research", "configuration", "KeyEntry"),
    ("research", "configuration", "SharedConfiguration"),
    ("research", "provider", "Provider"),
    ("research", "provider", "ProviderErrorKind"),
    ("research", "provider", "ProviderFactory"),
    ("research", "provider", "ResponseFormat"),
    ("research", "provider", "ThinkingKey"),
    ("research", "provider", "estimate_request_tokens"),
    ("research", "provider", "estimate_text_tokens"),
    ("research", "session_events", "EventSink"),
    ("research", "session_events", "SessionEvent"),
    ("research", "session_events", "ToolProgress"),
    ("research", "tools", "Approver"),
    ("research", "tools", "DEFAULT_OUTPUT_LIMITS"),
    ("research", "tools", "OutputRecorder"),
    ("research", "tools", "Tool"),
    ("research", "tools", "ToolCallContext"),
    ("research", "tools", "ToolRegistry"),
    ("research", "tools", "ToolResult"),
    ("research", "tools", "ToolRole"),
    ("research", "tools", "bound_head"),
    ("session", "provider", "CredentialStore"),
    ("session", "research", "ResearchUsageRecorder"),
    ("session", "agents", "ChildRuns"),
    ("session", "agents", "builtin"),
    ("session", "agents", "prompt_for"),
    ("session", "agents", "tool_policy"),
    ("session", "entry_tree", "entry_text"),
    ("session", "tools", "DEFAULT_OUTPUT_LIMITS"),
    ("session", "tools", "bound_head"),
    ("session", "tools", "current_timestamp"),
    ("session", "provider", "ProviderFactory"),
    ("session", "tools", "ToolPolicy"),
    ("session", "request_construction", "PrefixSections"),
    ("session", "request_construction", "render_catalog_section"),
    ("request_construction", "agents", "payload_subtask_report"),
    ("request_construction", "agents", "render_subtask_report"),
    ("agents", "configuration", "Configuration"),
    ("agents", "configuration", "FamilyField"),
    ("agents", "configuration", "KeyFamily"),
    ("agents", "configuration", "SharedConfiguration"),
    ("agents", "tools", "EffectOutcome"),
    ("agents", "tools", "ExecutionOutcome"),
    ("agents", "tools", "Termination"),
    ("agents", "tools", "Tool"),
    ("agents", "tools", "ToolCallContext"),
    ("agents", "tools", "ToolResult"),
    ("session", "agents", "SubagentTool"),
    ("agents", "configuration", "ConfigurationKey"),
    ("agents", "configuration", "KeyEntry"),
    ("agents", "entry_tree", "EntryOrdinal"),
    ("agents", "tools", "Action"),
    ("agents", "tools", "ApprovalGate"),
    ("agents", "tools", "Approver"),
    ("agents", "tools", "current_timestamp"),
    ("agents", "tools", "Decision"),
    ("agents", "tools", "ExternalPermissionAction"),
    ("agents", "tools", "SubagentSpawnAction"),
    ("agents", "tools", "SubagentWriteAction"),
    ("agents", "tools", "ToolPolicy"),
    ("compaction", "agents", "payload_subtask_report"),
    ("extensions", "lua", "InstructionBudget"),
    ("extensions", "lua", "LuaError"),
    ("extensions", "lua", "from_lua"),
    ("extensions", "lua", "sandboxed_state"),
    ("extensions", "lua", "to_lua"),
    ("tools", "configuration", "Configuration"),
    ("tools", "configuration", "ConfigurationKey"),
    ("tools", "configuration", "KeyEntry"),
    ("tools", "configuration", "SharedConfiguration"),
    ("tools", "entry_tree", "EntryTree"),
    ("tools", "input_admission", "InputAdmission"),
    ("tools", "project_memory", "ProjectMemory"),
    ("tools", "provider", "Provider"),
    ("tools", "provider", "DecisionModel"),
    ("tools", "session_events", "EventSink"),
    ("tools", "session_events", "SessionEvent"),
    ("tools", "session_events", "ToolProgress"),
    ("tools", "session_plan", "PlanWriter"),
    ("provider", "configuration", "Configuration"),
    ("provider", "configuration", "ConfigurationKey"),
    ("provider", "configuration", "KeyEntry"),
    ("compaction", "entry_tree", "entry_text"),
    ("compaction", "provider", "Provider"),
    ("compaction", "provider", "estimate_text_tokens"),
    ("compaction", "tools", "payload_tool_call"),
    ("compaction", "tools", "payload_tool_result"),
    ("compaction", "tools", "render_tool_result"),
    ("request_construction", "compaction", "decode_summary"),
    ("request_construction", "compaction", "masked_text"),
    ("request_construction", "compaction", "render_summary_message"),
    ("request_construction", "provider", "estimate_message_tokens"),
    ("request_construction", "provider", "estimate_request_tokens"),
    ("request_construction", "provider", "estimate_text_tokens"),
    ("request_construction", "provider", "estimate_tool_tokens"),
    ("session", "compaction", "encode_summary"),
    ("session", "compaction", "estimate_entries"),
    ("session", "compaction", "plan_mask"),
    ("session", "compaction", "reported_context_tokens"),
    ("session", "compaction", "select_cut"),
    ("session", "compaction", "should_compact"),
    ("session", "compaction", "summarize"),
    ("session", "compaction", "summarize_input"),
    ("session", "compaction", "tail_budget"),
    ("session", "compaction", "validate_checkpoint"),
    ("session", "provider", "CatalogStore"),
    ("session", "provider", "estimate_request_tokens"),
    ("session", "provider", "estimate_text_tokens"),
    ("session", "request_construction", "assemble_context_report"),
    ("session", "request_construction", "render_memory_section"),
    ("session", "request_construction", "render_plan_section"),
    ("session", "request_construction", "render_skills_section"),
    ("sandbox", "configuration", "Configuration"),
    ("sandbox", "configuration", "ConfigurationKey"),
    ("sandbox", "configuration", "KeyEntry"),
    ("sandbox", "configuration", "SharedConfiguration"),
    ("sandbox", "tools", "BashExecutor"),
    ("sandbox", "tools", "BashRequest"),
    ("sandbox", "tools", "CommandStart"),
    ("sandbox", "tools", "OwnedBashRequest"),
    ("sandbox", "tools", "TaskControl"),
    ("sandbox", "tools", "FileAccess"),
    ("session", "sandbox", "GuestBashExecutor"),
    ("session", "sandbox", "GuestFileAccess"),
    ("session", "sandbox", "SessionSandbox"),
    ("session", "sandbox", "AccessGrants"),
];

const SHARED: &[&str] = &["store", "project_state"];
const COMPOSITION_ROOT: &[&str] = &["lib", "bootstrap"];

const CONTRACTS: &[(&str, &str, &str)] = &[
    ("request_construction", "agents", "CatalogEntry"),
    ("request_construction", "agents", "DelegationCatalog"),
    ("request_construction", "agents", "OtherBackendSummary"),
    ("agents", "provider", "CatalogStore"),
    ("agents", "provider", "ToolCall"),
    ("agents", "tools", "ChildReport"),
    ("agents", "provider", "ModelReference"),
    ("agents", "provider", "ProviderSet"),
    ("agents", "provider", "Usage"),
    ("agents", "session_events", "ChildAccess"),
    ("agents", "session_events", "ChildDisposition"),
    ("agents", "session_events", "ChildSummary"),
    ("agents", "session_events", "TaskState"),
    ("agents", "tools", "OutputFileReference"),
    ("tools", "provider", "Usage"),
    ("tools", "session_events", "ChildAccess"),
    ("workflows", "agents", "ChildRunResult"),
    ("workflows", "agents", "ChildSpawnOutcome"),
    ("workflows", "agents", "ChildSpawnRequest"),
    ("workflows", "agents", "ChildSpawner"),
    ("workflows", "agents", "SpawnApprover"),
    ("workflows", "configuration", "Configuration"),
    ("workflows", "configuration", "ConfigurationKey"),
    ("workflows", "configuration", "KeyEntry"),
    ("workflows", "configuration", "SharedConfiguration"),
    ("workflows", "entry_tree", "EntryOrdinal"),
    ("workflows", "extensions", "TrustDecider"),
    ("workflows", "extensions", "TrustStore"),
    ("workflows", "lua", "InstructionBudget"),
    ("workflows", "lua", "LuaError"),
    ("workflows", "provider", "CatalogStore"),
    ("workflows", "provider", "ModelReference"),
    ("workflows", "provider", "ProviderSet"),
    ("workflows", "provider", "ToolCall"),
    ("workflows", "session_events", "EventSink"),
    ("workflows", "session_events", "SessionEvent"),
    ("workflows", "session_events", "TaskState"),
    ("workflows", "session_events", "WorkflowSummary"),
    ("workflows", "tools", "Action"),
    ("workflows", "tools", "Approver"),
    ("workflows", "tools", "Decision"),
    ("workflows", "tools", "EffectOutcome"),
    ("workflows", "tools", "ExecutionLocation"),
    ("workflows", "tools", "ExecutionOutcome"),
    ("workflows", "tools", "Termination"),
    ("workflows", "tools", "Tool"),
    ("workflows", "tools", "ToolCallContext"),
    ("workflows", "tools", "ToolResult"),
    ("workflows", "tools", "WorkflowFanoutAction"),
    ("workflows", "tools", "WorkflowScriptAction"),
    ("session", "workflows", "WorkflowsError"),
    ("session", "research", "ResearchError"),
    ("research", "entry_tree", "EntryOrdinal"),
    ("research", "provider", "ModelMessage"),
    ("research", "provider", "ModelReference"),
    ("research", "provider", "ModelRequest"),
    ("research", "provider", "ProviderError"),
    ("research", "provider", "ToolCall"),
    ("research", "provider", "Usage"),
    ("research", "session_events", "RequestKind"),
    ("research", "session_events", "ResearchDepth"),
    ("research", "session_events", "ResearchRunId"),
    ("research", "session_events", "ResearchRunState"),
    ("research", "session_events", "ResearchSummary"),
    ("research", "session_events", "StopReason"),
    ("research", "tools", "EffectOutcome"),
    ("research", "tools", "ExecutionLocation"),
    ("research", "tools", "ExecutionOutcome"),
    ("research", "tools", "Termination"),
    ("workflows", "session_events", "WorkflowRunId"),
    ("workflows", "session_events", "WorkflowRunState"),
    ("extensions", "entry_tree", "EntryOrdinal"),
    ("extensions", "provider", "AuthEntry"),
    ("extensions", "provider", "Credential"),
    ("extensions", "provider", "ModelEntry"),
    ("extensions", "provider", "ProviderDeclaration"),
    ("extensions", "provider", "ThinkingStyle"),
    ("extensions", "provider", "ToolCall"),
    ("input_admission", "entry_tree", "EntryKind"),
    ("input_admission", "entry_tree", "EntryOrdinal"),
    ("input_admission", "entry_tree", "EntryTreeError"),
    ("request_construction", "entry_tree", "EntryKind"),
    ("request_construction", "entry_tree", "EntryOrdinal"),
    ("request_construction", "entry_tree", "EntryTreeError"),
    ("request_construction", "tools", "ToolResult"),
    ("request_construction", "provider", "ImagePart"),
    ("request_construction", "provider", "ModelMessage"),
    ("request_construction", "provider", "ModelRequest"),
    ("request_construction", "provider", "ReasoningBlock"),
    ("session", "agents", "AgentsError"),
    ("session", "agents", "ChildRunRecord"),
    ("session", "agents", "ChildRunResult"),
    ("session", "agents", "ChildSpawnError"),
    ("session", "agents", "ChildSpawnOutcome"),
    ("session", "agents", "ChildSpawnRequest"),
    ("session", "agents", "ChildSpawner"),
    ("session", "agents", "SubagentsMaxConcurrentKey"),
    ("session", "session_events", "ChildDisposition"),
    ("session", "session_events", "ChildSummary"),
    ("session", "session_events", "TaskState"),
    ("session", "session_debug_log", "CacheOutcome"),
    ("session", "session_debug_log", "DebugEventKind"),
    ("tools", "session_debug_log", "CacheOutcome"),
    ("tools", "session_debug_log", "DebugEventKind"),
    ("sandbox", "session_debug_log", "DebugEventKind"),
    ("session", "tools", "ByteCount"),
    ("session", "tools", "OutputFile"),
    ("session", "tools", "OutputFileId"),
    ("session", "tools", "OutputFileReference"),
    ("session", "entry_tree", "EntryKind"),
    ("session", "entry_tree", "EntryOrdinal"),
    ("session", "entry_tree", "EntryTreeError"),
    ("session", "extensions", "RuntimeError"),
    ("session", "provider", "ModelResponse"),
    ("session", "provider", "ProviderError"),
    ("session", "provider", "ToolCall"),
    (
        "session",
        "request_construction",
        "RequestConstructionError",
    ),
    ("session", "tools", "Termination"),
    ("session", "tools", "ExecutionLocation"),
    ("session", "tools", "BackgroundTaskError"),
    ("session", "session_plan", "PlanEntry"),
    ("session", "session_plan", "SessionPlanError"),
    ("session_events", "entry_tree", "EntryOrdinal"),
    ("session_events", "provider", "Usage"),
    ("session_events", "session_plan", "PlanEntry"),
    ("request_construction", "session_plan", "PlanEntry"),
    ("request_construction", "project_memory", "MemoryIndex"),
    ("request_construction", "skills", "SkillCatalog"),
    ("skills", "provider", "ToolCall"),
    ("tools", "entry_tree", "EntryOrdinal"),
    ("tools", "entry_tree", "EntryTreeError"),
    ("tools", "input_admission", "InputAdmissionError"),
    ("tools", "session_events", "TaskDisposition"),
    ("tools", "session_events", "TaskId"),
    ("tools", "session_events", "TaskState"),
    ("tools", "session_events", "TaskSummary"),
    ("tools", "project_memory", "EntryDraft"),
    ("tools", "project_memory", "EntryUpdate"),
    ("tools", "project_memory", "MemoryEntry"),
    ("tools", "project_memory", "MemoryEntryType"),
    ("tools", "project_memory", "ProjectMemoryError"),
    ("tools", "project_memory", "SearchMatch"),
    ("tools", "project_memory", "calendar_date"),
    ("tools", "project_memory", "render_entry"),
    ("tools", "session_plan", "PlanEntry"),
    ("tools", "session_plan", "PlanEntryPriority"),
    ("tools", "session_plan", "PlanEntryStatus"),
    ("tools", "provider", "ToolCall"),
    ("tools", "provider", "ToolDefinition"),
    ("tools", "provider", "ModelRequest"),
    ("tools", "provider", "ModelMessage"),
    ("tools", "provider", "ModelReference"),
    ("tools", "provider", "ThinkingValue"),
    ("tools", "provider", "DecisionRequest"),
    ("tools", "provider", "DecisionResponse"),
    ("tools", "provider", "DecisionChoice"),
    ("extensions", "provider", "CatalogRead"),
    ("extensions", "provider", "CatalogReader"),
    ("extensions", "provider", "ModelEntry"),
    ("extensions", "provider", "ThinkingStyle"),
    ("extensions", "tools", "ExecutionLocation"),
    ("compaction", "entry_tree", "EntryKind"),
    ("compaction", "entry_tree", "EntryOrdinal"),
    ("compaction", "entry_tree", "EntryTreeError"),
    ("compaction", "entry_tree", "MessageEntry"),
    ("compaction", "provider", "ModelMessage"),
    ("compaction", "provider", "ModelRequest"),
    ("compaction", "provider", "ProviderError"),
    ("compaction", "provider", "Usage"),
    ("request_construction", "compaction", "MaskPlan"),
    ("request_construction", "provider", "Usage"),
    ("session", "compaction", "CompactionError"),
    ("session", "compaction", "CompactionSummaryPayload"),
    ("session", "compaction", "MaskPlan"),
    ("session", "provider", "ModelMessage"),
    ("session", "provider", "ModelRequest"),
    ("session", "provider", "ModelStreamEvent"),
    ("session", "provider", "ProviderErrorKind"),
    ("session", "provider", "Usage"),
    ("session", "request_construction", "ContextReport"),
    ("session", "request_construction", "UsageBaseline"),
    ("session", "session_events", "RequestKind"),
    ("session", "tools", "GrantKey"),
    ("session", "tools", "StoredGrantScope"),
    ("sandbox", "tools", "RawExit"),
    ("sandbox", "tools", "RawRun"),
    ("sandbox", "tools", "OutputCapture"),
    ("sandbox", "tools", "OutputSpool"),
    ("sandbox", "tools", "OutputTail"),
    ("sandbox", "tools", "Action"),
    ("sandbox", "tools", "EgressAction"),
    ("sandbox", "tools", "Decision"),
    ("sandbox", "tools", "AllowBasis"),
    ("sandbox", "tools", "GrantScope"),
    ("sandbox", "tools", "ExecutionLocation"),
    ("sandbox", "tools", "MAX_FILE_BYTES"),
    ("sandbox", "tools", "ReadFailure"),
    ("sandbox", "tools", "ApprovalMode"),
    ("sandbox", "tools", "ApprovalModeKey"),
];

fn source_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    files
}

fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory).expect("the src directory is readable");
    for entry in entries {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn feature_of(path: &Path) -> String {
    let relative = path
        .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .expect("a path under src");
    let first = relative
        .components()
        .next()
        .expect("a non-empty path")
        .as_os_str()
        .to_string_lossy()
        .to_string();
    match first.strip_suffix(".rs") {
        Some(stem) => stem.to_string(),
        None => first,
    }
}

fn production_text(path: &Path) -> String {
    let text = fs::read_to_string(path).expect("a readable source file");
    match text.find("#[cfg(test)]") {
        Some(cut) => text[..cut].to_string(),
        None => text,
    }
}

fn imports(text: &str) -> Vec<String> {
    let mut imports = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("use crate::") {
        rest = &rest[start + "use crate::".len()..];
        let Some(end) = rest.find(';') else {
            break;
        };
        collect_items(&rest[..end], &mut imports);
        rest = &rest[end..];
    }
    imports
}

fn collect_items(target: &str, imports: &mut Vec<String>) {
    if let Some(body) = target
        .strip_prefix('{')
        .and_then(|body| body.strip_suffix('}'))
    {
        collect_group("", body, imports);
    } else if let Some(index) = target.find("::{") {
        let prefix = &target[..index];
        let body = target[index + 3..]
            .strip_suffix('}')
            .expect("a closed group");
        collect_group(prefix, body, imports);
    } else {
        imports.push(target.to_string());
    }
}

fn collect_group(prefix: &str, body: &str, imports: &mut Vec<String>) {
    let mut depth = 0;
    let mut part = String::new();
    for character in body.chars() {
        match character {
            '{' => {
                depth += 1;
                part.push(character);
            }
            '}' => {
                depth -= 1;
                part.push(character);
            }
            ',' if depth == 0 => {
                push_part(prefix, &part, imports);
                part.clear();
            }
            _ => part.push(character),
        }
    }
    push_part(prefix, &part, imports);
}

fn push_part(prefix: &str, part: &str, imports: &mut Vec<String>) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }
    if prefix.is_empty() {
        collect_items(part, imports);
    } else {
        collect_items(&format!("{prefix}::{part}"), imports);
    }
}

fn edge(item: &str) -> Option<(String, String, String)> {
    let segments: Vec<&str> = item
        .split("::")
        .filter(|segment| !segment.is_empty())
        .collect();
    let destination = segments.first()?.to_string();
    let leaf = segments.last()?.to_string();
    Some((destination, leaf, item.to_string()))
}

#[test]
fn every_cross_feature_import_is_a_listed_capability_or_store_api() {
    let mut violations = Vec::new();
    for path in source_files() {
        let source = feature_of(&path);
        for item in imports(&production_text(&path)) {
            let Some((destination, leaf, _)) = edge(&item) else {
                continue;
            };
            if destination == source {
                continue;
            }
            if destination == "bootstrap" {
                violations.push(format!(
                    "{} imports {}::{}: features never import the composition root",
                    path.display(),
                    destination,
                    leaf
                ));
                continue;
            }
            if COMPOSITION_ROOT.contains(&source.as_str()) {
                continue;
            }
            if SHARED.contains(&destination.as_str()) {
                continue;
            }
            if ALLOWED.iter().chain(CONTRACTS.iter()).any(
                |(allowed_source, allowed_destination, allowed_leaf)| {
                    *allowed_source == source
                        && *allowed_destination == destination
                        && *allowed_leaf == leaf
                },
            ) {
                continue;
            }
            violations.push(format!(
                "{} imports {}::{}: not in the boundary matrix; a new capability is one \
                 ALLOWED entry and a published contract type one CONTRACTS entry",
                path.display(),
                destination,
                leaf
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "feature-boundary violations:\n{}",
        violations.join("\n")
    );
}
