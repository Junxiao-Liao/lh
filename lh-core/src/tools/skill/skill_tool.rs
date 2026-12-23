use std::path::PathBuf;

use rust_i18n::t;

use super::strings;

use crate::{
    provider::ToolCall,
    skills::{discover, load_skill},
    tools::{
        EffectOutcome, ExecutionLocation, ExecutionOutcome, Tool, ToolCallContext, ToolResult,
    },
};

pub(crate) struct SkillTool {
    workspace_root: PathBuf,
    current_dir: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl SkillTool {
    pub(crate) fn new(
        workspace_root: PathBuf,
        current_dir: Option<PathBuf>,
        home: Option<PathBuf>,
    ) -> Self {
        Self {
            workspace_root,
            current_dir,
            home,
        }
    }
}

#[async_trait::async_trait]
impl Tool for SkillTool {
    fn name(&self) -> &str {
        "skill"
    }

    fn description(&self) -> &str {
        crate::prompts::skill_tool_definition().description()
    }

    fn input_schema(&self) -> serde_json::Value {
        let definition = crate::prompts::skill_tool_definition();
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": definition.param("name")
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        let parsed: serde_json::Value = match serde_json::from_str(&call.arguments) {
            Ok(value) => value,
            Err(error) => {
                return rejected(
                    call,
                    t!(strings::INVALID_ARGUMENTS, detail = error.to_string()).to_string(),
                );
            }
        };
        let Some(object) = parsed.as_object() else {
            return rejected(
                call,
                t!(
                    strings::INVALID_ARGUMENTS,
                    detail = t!(strings::ARG_EXPECTED_OBJECT).as_ref()
                )
                .to_string(),
            );
        };
        for key in object.keys() {
            if key != "name" {
                return rejected(
                    call,
                    t!(
                        strings::INVALID_ARGUMENTS,
                        detail = t!(strings::ARG_UNKNOWN_KEY, key = key.as_str()).as_ref()
                    )
                    .to_string(),
                );
            }
        }
        let requested = match object.get("name") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(name)) if !name.trim().is_empty() => {
                Some(name.trim().to_owned())
            }
            Some(_) => {
                return rejected(
                    call,
                    t!(
                        strings::INVALID_ARGUMENTS,
                        detail = t!(strings::ARG_NAME_NONNULL).as_ref()
                    )
                    .to_string(),
                );
            }
        };

        let workspace_root = self.workspace_root.clone();
        let current_dir = self.current_dir.clone();
        let home = self.home.clone();
        let output = match requested {
            None => {
                let catalog = tokio::task::spawn_blocking(move || {
                    discover(&workspace_root, current_dir.as_deref(), home.as_deref())
                })
                .await
                .unwrap_or_default();
                if catalog.is_empty() {
                    t!(strings::EMPTY).to_string()
                } else {
                    catalog
                        .summaries
                        .iter()
                        .map(|s| format!("- {} ({}): {}", s.name, s.source.as_str(), s.description))
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            Some(name) => {
                let lookup_name = name.clone();
                let found = tokio::task::spawn_blocking(move || {
                    load_skill(
                        &workspace_root,
                        current_dir.as_deref(),
                        home.as_deref(),
                        &lookup_name,
                    )
                })
                .await
                .ok()
                .flatten();
                match found {
                    Some(doc) => format!(
                        "# Skill: {} ({})\n\n{}",
                        doc.summary.name,
                        doc.summary.source.as_str(),
                        doc.body
                    ),
                    None => {
                        return rejected(
                            call,
                            t!(strings::NOT_FOUND, name = name.as_str()).to_string(),
                        );
                    }
                }
            }
        };

        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: call.call_id.clone(),
            tool_name: call.tool_name.clone(),
            operation: call.arguments.clone(),
            execution_outcome: ExecutionOutcome::Completed,
            effect_outcome: EffectOutcome::None,
            termination: None,
            exit_code: None,
            bounded_output: Some(output),
            omission: None,
            output_file: None,
            output_unavailable: false,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        }
    }
}

fn rejected(call: &ToolCall, message: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}
