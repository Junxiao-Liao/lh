use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use agent_client_protocol::{v1, v2};
use lh_core::api::tools::{
    Answer, AnswerError, Answerer, ApprovalPrompt, ExecutionLocation, GrantScope, StoredGrantScope,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::capabilities::{
    OPTION_ALLOW_ONCE, OPTION_ALLOW_PROJECT, OPTION_ALLOW_SESSION, OPTION_REJECT_ONCE,
};

pub(super) type AnswerReplySender =
    Arc<Mutex<Option<oneshot::Sender<Result<Answer, AnswerError>>>>>;

#[derive(Clone, Debug)]
pub(super) struct OwnedPermissionRequest {
    pub title: String,
    pub description: String,
    pub scopes: Vec<GrantScope>,
    pub command: Option<String>,
    pub raw_input: serde_json::Value,
    pub kind: super::domain::ToolKindIr,
    pub locations: Vec<std::path::PathBuf>,
    pub responder: AnswerReplySender,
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

pub(super) fn v1_permission_options(scopes: &[GrantScope]) -> Vec<v1::schema::PermissionOption> {
    let mut options = Vec::with_capacity(scopes.len() + 1);
    for &scope in scopes {
        let (id, name, kind) = scope_descriptor(scope);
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
        "Deny",
        v1::schema::PermissionOptionKind::RejectOnce,
    ));
    options
}

pub(super) fn v2_permission_options(scopes: &[GrantScope]) -> Vec<v2::schema::PermissionOption> {
    let mut options = Vec::with_capacity(scopes.len() + 1);
    for &scope in scopes {
        let (id, name, kind) = scope_descriptor(scope);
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
        "Deny",
        v2::schema::PermissionOptionKind::RejectOnce,
    ));
    options
}

#[derive(Clone, Copy)]
enum OptionKind {
    AllowOnce,
    AllowAlways,
}

fn scope_descriptor(scope: GrantScope) -> (&'static str, String, OptionKind) {
    match scope {
        GrantScope::Once => (
            OPTION_ALLOW_ONCE,
            rust_i18n::t!(super::strings::PERMISSION_ALLOW_ONCE).to_string(),
            OptionKind::AllowOnce,
        ),
        GrantScope::Session => (
            OPTION_ALLOW_SESSION,
            rust_i18n::t!(super::strings::PERMISSION_ALLOW_SESSION).to_string(),
            OptionKind::AllowAlways,
        ),
        GrantScope::Project => (
            OPTION_ALLOW_PROJECT,
            rust_i18n::t!(super::strings::PERMISSION_ALLOW_PROJECT).to_string(),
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
                rust_i18n::t!(super::strings::ERROR_CONNECTION_CLOSED).as_ref(),
            ));
        }
        let (answer_tx, answer_rx) = oneshot::channel();
        let command = match prompt.action {
            lh_core::api::tools::Action::Command(command) => Some(command.command.clone()),
            lh_core::api::tools::Action::Egress(egress) => egress.command.clone(),
            _ => None,
        };
        let description = if prompt.verdict.reason().is_empty() {
            format!("{} {}", prompt.action.kind(), prompt.action.resource())
        } else {
            format!(
                "{} {} ({})",
                prompt.action.kind(),
                prompt.action.resource(),
                prompt.verdict.reason()
            )
        };
        let mut raw_input = serde_json::json!({
            "kind": prompt.action.kind(),
            "resource": prompt.action.resource(),
            "location": match prompt.location {
                ExecutionLocation::Host => "host",
                ExecutionLocation::Sandbox => "sandbox",
            },
        });
        if let Some(command_text) = &command
            && let Some(object) = raw_input.as_object_mut()
        {
            object.insert("command".to_owned(), serde_json::json!(command_text));
        }
        let (kind, locations) = match prompt.action {
            lh_core::api::tools::Action::PathWrite(action) => {
                (super::domain::ToolKindIr::Edit, vec![action.path.clone()])
            }
            lh_core::api::tools::Action::PathRead(action) => {
                (super::domain::ToolKindIr::Read, vec![action.path.clone()])
            }
            lh_core::api::tools::Action::Command(_) | lh_core::api::tools::Action::Egress(_) => {
                (super::domain::ToolKindIr::Execute, Vec::new())
            }
            _ => (super::domain::ToolKindIr::Other, Vec::new()),
        };
        let request = OwnedPermissionRequest {
            title: rust_i18n::t!(
                super::strings::PERMISSION_APPROVE,
                kind = prompt.action.kind()
            )
            .to_string(),
            description,
            scopes: prompt.scopes.to_vec(),
            command,
            raw_input,
            kind,
            locations,
            responder: Arc::new(Mutex::new(Some(answer_tx))),
        };
        self.tx.send(request).map_err(|_| {
            AnswerError::new(
                rust_i18n::t!(super::strings::ERROR_PERMISSION_HANDLER_CLOSED).as_ref(),
            )
        })?;
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(AnswerError::new(
                rust_i18n::t!(super::strings::ERROR_PERMISSION_DROPPED).as_ref(),
            )),
            result = answer_rx => result.map_err(|_| {
                AnswerError::new(rust_i18n::t!(super::strings::ERROR_PERMISSION_DROPPED).as_ref())
            })?,
        }
    }
}
