use std::io::{self, Write};

use super::{
    args::{ExecOptions, ExecOutputMode, exit_code},
    events::current_execution_location,
    output::{
        ExecErrorKind, ExecJsonResult, ExecJsonlEvent, ExecStatus, TypedExecError, redact_text,
        strip_ansi,
    },
};

pub(super) struct ExecFailure {
    pub session_id: String,
    pub model: Option<String>,
    pub status: ExecStatus,
    pub kind: ExecErrorKind,
    pub message: String,
    pub code: i32,
    pub secrets: Vec<String>,
}

impl ExecFailure {
    pub(super) fn invalid(message: impl Into<String>) -> Self {
        Self {
            session_id: String::new(),
            model: None,
            status: ExecStatus::Invalid,
            kind: ExecErrorKind::Configuration,
            message: message.into(),
            code: exit_code::INVALID,
            secrets: Vec::new(),
        }
    }

    pub(super) fn failed(message: impl Into<String>) -> Self {
        Self {
            session_id: String::new(),
            model: None,
            status: ExecStatus::Failed,
            kind: ExecErrorKind::Configuration,
            message: message.into(),
            code: exit_code::FAILURE,
            secrets: Vec::new(),
        }
    }

    pub(super) fn with_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = session_id.into();
        self
    }

    pub(super) fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub(super) fn with_secrets(mut self, secrets: Vec<String>) -> Self {
        self.secrets = secrets;
        self
    }

    pub(super) fn emit(self, options: &ExecOptions) -> i32 {
        let clean = redact_text(&strip_ansi(&self.message), &self.secrets);
        match options.output {
            ExecOutputMode::Text => {
                let _ = writeln!(io::stderr().lock(), "lh: {clean}");
            }
            ExecOutputMode::Json => {
                let result = self.build_json_result(clean, options.allow_mutations);
                if let Ok(encoded) = serde_json::to_string(&result) {
                    let _ = writeln!(io::stdout().lock(), "{encoded}");
                }
            }
            ExecOutputMode::Jsonl => {
                let result = self.build_json_result(clean.clone(), options.allow_mutations);
                if let Ok(line) = serde_json::to_string(&ExecJsonlEvent::Error {
                    kind: self.kind,
                    message: clean,
                }) {
                    let _ = writeln!(io::stdout().lock(), "{line}");
                }
                if let Ok(line) = serde_json::to_string(&ExecJsonlEvent::Result {
                    result: Box::new(result),
                }) {
                    let _ = writeln!(io::stdout().lock(), "{line}");
                }
            }
        }
        self.code
    }

    fn build_json_result(&self, clean: String, allow_mutations: bool) -> ExecJsonResult {
        ExecJsonResult {
            session_id: self.session_id.clone(),
            status: self.status,
            final_text: String::new(),
            reason: Some(clean.clone()),
            allow_mutations,
            execution_location: current_execution_location(),
            model: self.model.clone(),
            usage: None,
            children: Vec::new(),
            tasks: Vec::new(),
            pending_approval: None,
            error: Some(TypedExecError {
                kind: self.kind,
                message: clean,
            }),
        }
    }
}
