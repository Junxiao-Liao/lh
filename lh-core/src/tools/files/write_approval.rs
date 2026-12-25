use std::path::Path;

use crate::tools::{
    Action, Decision, ExecutionLocation, PathReadAction, PathWriteAction, PathWriteKind,
    ToolCallContext, ToolResult, interrupted_tool_result,
};

pub(crate) struct PreparedWrite<'a> {
    pub path: &'a Path,
    pub kind: PathWriteKind,
    pub diff: String,
}

pub(crate) struct WriteApproval<'a> {
    pub call: &'a crate::provider::ToolCall,
    pub context: &'a ToolCallContext<'a>,
    pub location: ExecutionLocation,
    pub operation: &'a str,
}

impl WriteApproval<'_> {
    pub(crate) async fn authorize(&self, write: PreparedWrite<'_>) -> Result<(), Box<ToolResult>> {
        self.require(&Action::PathWrite(PathWriteAction {
            path: write.path.to_path_buf(),
            location: self.location,
            kind: write.kind,
            diff: write.diff,
        }))
        .await
    }

    pub(crate) async fn reveal_failure(
        &self,
        path: &Path,
        failure: Box<ToolResult>,
    ) -> Box<ToolResult> {
        let read = Action::PathRead(PathReadAction {
            path: path.to_path_buf(),
            location: self.location,
        });
        match self.require(&read).await {
            Ok(()) => failure,
            Err(denied) => denied,
        }
    }

    async fn require(&self, action: &Action) -> Result<(), Box<ToolResult>> {
        let context = self.context;
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => {
                return Err(Box::new(interrupted_tool_result(self.call, self.location)));
            }
            decision = context.approval.authorize(action, context.call_entry, context.now, &context.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => Ok(()),
            Decision::Denied { reason } => Err(Box::new(crate::tools::edit::rejected(
                self.call,
                self.operation.to_owned(),
                reason,
            ))),
        }
    }
}
