#![allow(clippy::unwrap_used, clippy::expect_used)]

#[allow(unused_imports)]
use lh_core::bootstrap::{
    AuthDatabase, ProjectDatabase, UserDatabase, build_catalog_fetcher, build_decision_provider,
    build_login_registry, build_openai_login, build_provider, build_provider_factory,
    build_provider_factory_with_flows, build_provider_set, build_provider_with_flows,
    copy_extension, diff_extension, discover_skills, extension_config_keys, install_extension,
    list_extensions, list_research_runs, list_sessions, load_skill, open_auth_database,
    open_auto_study_store, open_catalog_store, open_configuration_writer, open_credential_store,
    open_headless_runner, open_project_database, open_project_grants, open_project_install_store,
    open_read_only_existing_session, open_runner, open_session, open_trust_store,
    open_user_database, open_user_install_store, read_research_passage, remove_extension,
    revert_extension, scaffold_extension, session_exists, sync_extensions,
    verify_extension_directory,
};
#[allow(unused_imports)]
use lh_core::{
    Action, Answer, AnswerError, Answerer, ApplyModelKey, ApprovalError, ApprovalPrompt, AskTool,
    AuthEntry,
    AutoStudy, AutoStudyError, AutoStudyStore, BUILTIN_BACKEND, BackendName, BackendResolutionError,
    BashTool,
    CatalogEntry, CatalogFetcher, CatalogReader, CatalogStore, CommandAction, CompactionOutcome,
    CompletedTurn, ConfigKeyDecl, Configuration, ConfigurationError, ConfigurationKey,
    ConfigurationWriter, ContextReport, ContextSection, ContextSectionKind, CopyResult, Credential,
    CredentialStore, DatabaseError, DecisionChoice, DecisionModel, DecisionProvider,
    DecisionRequest, DebugLogMaxBytesKey, DebugLogMaxFilesKey, DecisionResponse, DecisionReviewer,
    DeclaredProvider, DelegationBackend, DelegationCatalog, EditMode, EditModeKey, EgressAction,
    EffectOutcome, Endpoints, EntryKind, EntryOrdinal, EntryTreeError, EventSink,
    ExecutionLocation, ExecutionOutcome, ExternalEntry, FinishReason, GitSource,
    GrantColumns, GrantId, GrantKind, GrantRecord, GrantRow, GrantScope, ImagePart,
    InputAdmissionError, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, InstallStore, Interrupt, KeyEntry, KindTotals, ListedExtension, LoginFlow,
    LoginRegistry, LoginTokens, MessageEntry,
    ModelCapabilities, ModelEntry, ModelKey, ModelMessage, ModelReference, ModelRequest,
    ModelResponse, ModelStreamEvent, NullEventSink,
    OpenAiLogin, OtherBackendSummary, OutputFileError, PathReadAction, PathWriteAction, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, ProjectGrantError,
    ProjectGrantStore, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind, ProviderSet,
    QuestionAnswer, QuestionAsker, QuestionError, QuestionOption, QuestionPrompt,
    ReaderRegistry, ReasoningBlock, RequestConstructionError, RequestKind, ResearchDefaultDepthKey,
    ResearchDepth, ResearchError, ResearchFetchToolsKey, ResearchLaunch, ResearchListing,
    ResearchModelKey, ResearchOutcome, ResearchParallelKey, ResearchRunId, ResearchRunRecord,
    ResearchRunState, ResearchSearchToolsKey, ResearchSummary, ResearchUsageRecorder,
    ResponseFormat, RetainedPassage, Reviewer, ReviewerEffortKey, ReviewerModelKey, Secret,
    SecretDecl, StopReason,
    SessionCapabilities, SessionDatabase, SessionError, SessionEvent, SessionGrants, SessionId,
    SessionListing, SessionMetadata, SessionOwnership, SessionPlanError, SessionRunner,
    SharedConfiguration, SideAnswer, SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource,
    SkillSummary, StateError, StoredGrantScope, SubagentsBackendKey,
    SubmitHandle, SyncEntry, Termination, ThinkingKey, ThinkingStyle, ThinkingValue, TimestampMs,
    Tool, ToolCall, ToolCallContext, ToolDefinition, ToolOutcome, ToolProgress, ToolRegistry,
    ToolResult, ToolRole, TrustDecider, TrustRecord, TrustStore, TurnLoopError, UnavailableAsker,
    Usage,
    UsageBaseline, UsageTotals, Verdict, VerdictKind, VerifyReport, WorkflowsBackendKey, WriteScope, all_catalog_entries,
    api_key_env_var, auth_headers, default_backend_name, ensure_state_tree, extension_config_key_name,
    extension_secret_provider_id, parent_catalog, resolve_backend, resolve_credential, resolve_named_backend,
    resolve_workspace_root, sessions_directory,
};

#[test]
fn the_facade_is_public() {}

#[test]
fn approver_cannot_install_reviewer() {
    let valid = r#"
pub async fn check(
    approver: &lh_core::testing::tools::Approver<'_>,
    action: &lh_core::Action,
    entry: lh_core::EntryOrdinal,
    now: lh_core::TimestampMs,
) -> lh_core::testing::tools::Decision {
    approver.authorize(action, entry, now).await
}
"#;
    let invalid = r#"
pub fn install(approver: &mut lh_core::testing::tools::Approver<'_>) {
    approver.set_reviewer(Box::new(lh_core::FailClosedReviewer));
}
"#;

    let (rlib, dep_dirs) = locate_lh_core_artifacts();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let temp = TempDir::new("approver_compile_fail");

    let mut args = vec![
        "--edition=2024".to_string(),
        "--crate-type=lib".to_string(),
        "--emit=metadata".to_string(),
        format!("--extern=lh_core={}", rlib.display()),
    ];
    for dir in &dep_dirs {
        args.push(format!("-Ldependency={}", dir.display()));
    }
    let args_path = temp.path.join("rustc.args");
    std::fs::write(&args_path, args.join("\n")).expect("write rustc args file");
    let at_args = format!("@{}", args_path.display());

    let valid_rs = temp.path.join("valid.rs");
    std::fs::write(&valid_rs, valid).expect("write valid probe");
    let valid_out = std::process::Command::new(&rustc)
        .arg(&at_args)
        .arg("-o")
        .arg(temp.path.join("libvalid.rmeta"))
        .arg(&valid_rs)
        .output()
        .expect("run rustc on valid probe");
    assert!(
        valid_out.status.success(),
        "valid Approver probe failed to compile:\n{}",
        String::from_utf8_lossy(&valid_out.stderr)
    );

    let invalid_rs = temp.path.join("invalid.rs");
    std::fs::write(&invalid_rs, invalid).expect("write invalid probe");
    let invalid_out = std::process::Command::new(&rustc)
        .arg(&at_args)
        .arg("-o")
        .arg(temp.path.join("libinvalid.rmeta"))
        .arg(&invalid_rs)
        .output()
        .expect("run rustc on invalid probe");
    assert!(
        !invalid_out.status.success(),
        "Approver must not expose set_reviewer"
    );
    let stderr = String::from_utf8_lossy(&invalid_out.stderr);
    assert!(
        stderr.contains("set_reviewer"),
        "expected set_reviewer compile error, got:\n{stderr}"
    );
}

fn locate_lh_core_artifacts() -> (std::path::PathBuf, Vec<std::path::PathBuf>) {
    let exe = std::env::current_exe().expect("current test executable");
    let exe_dir = exe.parent().expect("test binary parent directory");
    if exe_dir.file_name().is_some_and(|name| name == "deps") {
        let rlib = latest_rlib_in(exe_dir).expect("liblh_core-*.rlib in deps directory");
        return (rlib, vec![exe_dir.to_path_buf()]);
    }

    let build_root = exe_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .expect("build directory ancestor for current test binary");
    let core_build = build_root.join("lh-core");
    let mut rlibs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&core_build) {
        for entry in entries.flatten() {
            let out_dir = entry.path().join("out");
            if let Some(rlib) = latest_rlib_in(&out_dir) {
                rlibs.push(rlib);
            }
        }
    }
    let rlib = rlibs
        .into_iter()
        .max_by_key(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        })
        .expect("liblh_core-*.rlib under build/lh-core/*/out");

    let mut dep_dirs = Vec::new();
    if let Ok(pkgs) = std::fs::read_dir(build_root) {
        for pkg in pkgs.flatten() {
            if let Ok(hashes) = std::fs::read_dir(pkg.path()) {
                for hash in hashes.flatten() {
                    let out_dir = hash.path().join("out");
                    if out_dir.is_dir() {
                        dep_dirs.push(out_dir);
                    }
                }
            }
        }
    }
    (rlib, dep_dirs)
}

fn latest_rlib_in(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.starts_with("liblh_core-") && name.ends_with(".rlib"))
        })
        .max_by_key(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        })
}

struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let unique = format!(
            "lh_{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
