mod actions;
mod parse;

use std::{path::PathBuf, sync::Arc};

use rust_i18n::t;
use serde_json::{Value as Json, json};

use crate::{
    configuration::SharedConfiguration,
    provider::{ProviderSet, ToolCall},
    tools::{Tool, ToolCallContext, ToolResult},
};

use crate::agents::{ChildSpawner, strings::INVALID_ARGUMENTS};

use self::{
    actions::{ResumeActionSpec, SpawnActionSpec},
    parse::{Action, parse_action},
};

pub(crate) struct SubagentTool {
    pub(super) spawner: Arc<dyn ChildSpawner>,
    pub(super) configuration: SharedConfiguration,
    pub(super) providers: ProviderSet,
    pub(super) workspace_root: PathBuf,
    pub(super) session_id: String,
}

impl SubagentTool {
    pub(crate) fn new(
        spawner: Arc<dyn ChildSpawner>,
        configuration: SharedConfiguration,
        providers: ProviderSet,
        workspace_root: PathBuf,
        session_id: &str,
    ) -> Self {
        Self {
            spawner,
            configuration,
            providers,
            workspace_root,
            session_id: session_id.to_owned(),
        }
    }
}

#[async_trait::async_trait]
impl Tool for SubagentTool {
    fn name(&self) -> &str {
        "subagent"
    }

    fn description(&self) -> &str {
        crate::prompts::subagent_tool_definition().description()
    }

    fn input_schema(&self) -> Json {
        let definition = crate::prompts::subagent_tool_definition();
        let configuration = self.configuration.get();
        let agents = super::catalog::catalog_entries(&configuration)
            .into_iter()
            .filter(|agent| agent.enabled)
            .collect::<Vec<_>>();
        let names = agents.iter().map(|agent| &agent.name).collect::<Vec<_>>();
        let choices = agents
            .iter()
            .map(|agent| format!("{}: {}", agent.name, agent.description))
            .collect::<Vec<_>>()
            .join(" ");
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["spawn", "resume", "cancel", "inspect"],
                    "description": definition.param("action")
                },
                "agent": {
                    "type": "string",
                    "enum": names,
                    "description": format!("{} {choices}", definition.param("agent"))
                },
                "task": {
                    "type": "string",
                    "description": definition.param("task")
                },
                "description": {
                    "type": "string",
                    "description": definition.param("description")
                },
                "model": {
                    "type": "string",
                    "description": definition.param("model")
                },
                "background": {
                    "type": "boolean",
                    "description": definition.param("background")
                },
                "child_id": {
                    "type": "string",
                    "description": definition.param("child_id")
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        let action = match parse_action(&call.arguments) {
            Ok(action) => action,
            Err(detail) => {
                return self.rejected(
                    call,
                    t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string(),
                );
            }
        };
        match action {
            Action::Spawn {
                agent,
                task,
                label,
                model,
                background,
            } => {
                self.execute_spawn(
                    call,
                    context,
                    SpawnActionSpec {
                        requested_agent: agent,
                        task,
                        label,
                        requested_model: model,
                        background,
                    },
                )
                .await
            }
            Action::Resume {
                child_id,
                agent,
                task,
                label,
                model,
                background,
            } => {
                Box::pin(self.execute_resume(
                    call,
                    context,
                    ResumeActionSpec {
                        child_id,
                        requested_agent: agent,
                        requested_task: task,
                        requested_label: label,
                        requested_model: model,
                        background,
                    },
                ))
                .await
            }
            Action::Cancel { child_id } => self.execute_cancel(call, context, child_id).await,
            Action::Inspect { child_id } => self.execute_inspect(call, context, child_id).await,
        }
    }
}
