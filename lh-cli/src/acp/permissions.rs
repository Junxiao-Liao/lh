use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_client_protocol::{v1, v2};
use lh_core::api::tools::{
    Action, Answer, AnswerError, Answerer, ApprovalPrompt, ExecutionLocation, GrantScope,
    StoredGrantScope,
};
use rust_i18n::t;
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{
    capabilities::{
        OPTION_ALLOW_ONCE, OPTION_ALLOW_PROJECT, OPTION_ALLOW_SESSION, OPTION_REJECT_ONCE,
    },
    domain::ToolKindIr,
};
use crate::approval::{always_key, describe_action, describe_always};

pub(super) type AnswerReplySender =
    Arc<Mutex<Option<oneshot::Sender<Result<Answer, AnswerError>>>>>;

#[derive(Clone, Debug)]
pub(super) struct OwnedPermissionRequest {
    pub title: String,
    pub description: String,
    pub scopes: Vec<GrantScope>,
    pub always: Option<String>,
    pub command: Option<OwnedCommand>,
    pub raw_input: serde_json::Value,
    pub details: Option<String>,
    pub kind: ToolKindIr,
    pub locations: Vec<PathBuf>,
    pub responder: AnswerReplySender,
}

#[derive(Clone, Debug)]
pub(super) struct OwnedCommand {
    pub text: String,
    pub working_directory: PathBuf,
}

fn raw_input(prompt: &ApprovalPrompt<'_>) -> serde_json::Value {
    let details = match prompt.action {
        Action::Command(command) => Some(("command", json!(command.command))),
        Action::Egress(egress) => egress
            .command
            .as_ref()
            .map(|command| ("command", json!(command))),
        Action::PathWrite(write) => Some(("diff", json!(write.diff))),
        Action::MemoryWrite(write) => Some(("entry", json!(write.entry_text))),
        Action::SubagentSpawn(spawn) => Some(("task", json!(spawn.task))),
        Action::SubagentWrite(write) => Some(("task", json!(write.task))),
        Action::DynamicWorkflowScript(script) => Some(("script", json!(script.script))),
        Action::McpToolCall(call) => Some(("arguments", call.arguments.clone())),
        Action::PathRead(_) | Action::DynamicWorkflowFanout(_) => None,
    };
    let web_request = match prompt.action {
        Action::Egress(egress) => egress.web_request.as_ref(),
        _ => None,
    }
    .into_iter()
    .flat_map(|request| {
        [
            ("method", json!(request.method)),
            ("url", json!(request.url)),
        ]
    });
    let common = [
        ("kind", json!(prompt.action.kind())),
        ("resource", json!(prompt.action.resource())),
        (
            "location",
            json!(match prompt.location {
                ExecutionLocation::Host => "host",
                ExecutionLocation::Sandbox => "sandbox",
            }),
        ),
    ];
    common
        .into_iter()
        .chain(details)
        .chain(web_request)
        .map(|(name, value)| (name.to_owned(), value))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

pub(super) fn answer_from_option_id(offered: &[GrantScope], option_id: &str) -> Answer {
    match option_id {
        OPTION_ALLOW_ONCE if offered.contains(&GrantScope::Once) => Answer::Once,
        OPTION_ALLOW_SESSION if offered.contains(&GrantScope::Session) => {
            Answer::Forever(StoredGrantScope::Session)
        }
        OPTION_ALLOW_PROJECT if offered.contains(&GrantScope::Project) => {
            Answer::Forever(StoredGrantScope::Project)
        }
        _ => Answer::Reject,
    }
}

pub(super) fn v1_permission_options(
    request: &OwnedPermissionRequest,
) -> Vec<v1::schema::PermissionOption> {
    let mut options = Vec::with_capacity(request.scopes.len() + 1);
    for &scope in &request.scopes {
        let (id, name, kind) = scope_descriptor(scope, request.always.as_deref());
        options.push(v1::schema::PermissionOption::new(
            id,
            name,
            match kind {
                OptionKind::AllowOnce => v1::schema::PermissionOptionKind::AllowOnce,
                OptionKind::AllowAlways => v1::schema::PermissionOptionKind::AllowAlways,
            },
        ));
    }
    options.push(v1::schema::PermissionOption::new(
        OPTION_REJECT_ONCE,
        t!(super::strings::PERMISSION_DENY).to_string(),
        v1::schema::PermissionOptionKind::RejectOnce,
    ));
    options
}

pub(super) fn v2_permission_options(
    request: &OwnedPermissionRequest,
) -> Vec<v2::schema::PermissionOption> {
    let mut options = Vec::with_capacity(request.scopes.len() + 1);
    for &scope in &request.scopes {
        let (id, name, kind) = scope_descriptor(scope, request.always.as_deref());
        options.push(v2::schema::PermissionOption::new(
            id,
            name,
            match kind {
                OptionKind::AllowOnce => v2::schema::PermissionOptionKind::AllowOnce,
                OptionKind::AllowAlways => v2::schema::PermissionOptionKind::AllowAlways,
            },
        ));
    }
    options.push(v2::schema::PermissionOption::new(
        OPTION_REJECT_ONCE,
        t!(super::strings::PERMISSION_DENY).to_string(),
        v2::schema::PermissionOptionKind::RejectOnce,
    ));
    options
}

#[derive(Clone, Copy)]
enum OptionKind {
    AllowOnce,
    AllowAlways,
}

fn scope_descriptor(scope: GrantScope, always: Option<&str>) -> (&'static str, String, OptionKind) {
    let what = always.unwrap_or_default();
    match scope {
        GrantScope::Once => (
            OPTION_ALLOW_ONCE,
            t!(super::strings::PERMISSION_ALLOW_ONCE).to_string(),
            OptionKind::AllowOnce,
        ),
        GrantScope::Session => (
            OPTION_ALLOW_SESSION,
            t!(super::strings::PERMISSION_ALLOW_SESSION, what = what).to_string(),
            OptionKind::AllowAlways,
        ),
        GrantScope::Project => (
            OPTION_ALLOW_PROJECT,
            t!(super::strings::PERMISSION_ALLOW_PROJECT, what = what).to_string(),
            OptionKind::AllowAlways,
        ),
    }
}

pub(super) struct AcpAnswerer {
    tx: mpsc::UnboundedSender<OwnedPermissionRequest>,
    closed: Arc<AtomicBool>,
}

impl AcpAnswerer {
    pub(super) fn new(
        tx: mpsc::UnboundedSender<OwnedPermissionRequest>,
        closed: Arc<AtomicBool>,
    ) -> Self {
        Self { tx, closed }
    }
}

#[async_trait::async_trait]
impl Answerer for AcpAnswerer {
    async fn decide(
        &self,
        prompt: &ApprovalPrompt<'_>,
        cancel: &CancellationToken,
    ) -> Result<Answer, AnswerError> {
        if self.closed.load(Ordering::Relaxed) || cancel.is_cancelled() {
            return Err(AnswerError::new(
                t!(super::strings::ERROR_CONNECTION_CLOSED).as_ref(),
            ));
        }
        let (answer_tx, answer_rx) = oneshot::channel();
        let content = describe_action(prompt.action, Path::new(""));
        let command = match prompt.action {
            Action::Command(command) => Some(OwnedCommand {
                text: command.command.clone(),
                working_directory: command.working_directory.clone(),
            }),
            _ => None,
        };
        let details = content.details.text().map(str::to_owned);
        let description = [
            prompt.verdict.reason(),
            details.as_deref().unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
        let (kind, locations) = match prompt.action {
            Action::PathWrite(action) => (ToolKindIr::Edit, vec![action.path.clone()]),
            Action::PathRead(action) => (ToolKindIr::Read, vec![action.path.clone()]),
            Action::Egress(action) if action.web_request.is_some() => {
                (ToolKindIr::Fetch, Vec::new())
            }
            Action::Command(_) | Action::Egress(_) => (ToolKindIr::Execute, Vec::new()),
            _ => (ToolKindIr::Other, Vec::new()),
        };
        let request = OwnedPermissionRequest {
            title: content.question,
            description,
            scopes: prompt.scopes.to_vec(),
            always: always_key(prompt).map(|key| describe_always(key, Path::new(""))),
            command,
            raw_input: raw_input(prompt),
            details,
            kind,
            locations,
            responder: Arc::new(Mutex::new(Some(answer_tx))),
        };
        self.tx.send(request).map_err(|_| {
            AnswerError::new(t!(super::strings::ERROR_PERMISSION_HANDLER_CLOSED).as_ref())
        })?;
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(AnswerError::new(
                t!(super::strings::ERROR_PERMISSION_DROPPED).as_ref(),
            )),
            result = answer_rx => result.map_err(|_| {
                AnswerError::new(t!(super::strings::ERROR_PERMISSION_DROPPED).as_ref())
            })?,
        }
    }
}
