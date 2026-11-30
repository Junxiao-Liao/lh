use std::path::PathBuf;

use rust_i18n::t;

use crate::{
    provider::ToolCall,
    tools::{
        EffectOutcome, ExecutionLocation, ExecutionOutcome, Tool, ToolCallContext, ToolResult,
    },
};

use super::{
    discovery::{discover, load_skill},
    strings::{EMPTY, INVALID_ARGUMENTS, NOT_FOUND},
};

pub struct SkillTool {
    workspace_root: PathBuf,
    current_dir: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl SkillTool {
    pub fn new(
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
        "Load a skill's full instructions on demand by name, or list available built-in, user and project skills."
    }

    fn input_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Skill name to load. Omit to list all available skills."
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
                    t!(INVALID_ARGUMENTS, detail = error.to_string()).to_string(),
                );
            }
        };
        let Some(object) = parsed.as_object() else {
            return rejected(
                call,
                t!(INVALID_ARGUMENTS, detail = "expected a JSON object").to_string(),
            );
        };
        for key in object.keys() {
            if key != "name" {
                return rejected(
                    call,
                    t!(
                        INVALID_ARGUMENTS,
                        detail = format!("unknown argument key {key}")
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
                    t!(INVALID_ARGUMENTS, detail = "name must be a non-empty string").to_string(),
                );
            }
        };

        let output = match requested {
            None => {
                let catalog = discover(
                    &self.workspace_root,
                    self.current_dir.as_deref(),
                    self.home.as_deref(),
                );
                if catalog.is_empty() {
                    t!(EMPTY).to_string()
                } else {
                    catalog
                        .summaries
                        .iter()
                        .map(|s| format!("- {} ({}): {}", s.name, s.source.as_str(), s.description))
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            Some(name) => match load_skill(
                    &self.workspace_root,
                    self.current_dir.as_deref(),
                    self.home.as_deref(),
                    &name,
                ) {
                Some(doc) => format!(
                    "# Skill: {} ({})\n\n{}",
                    doc.summary.name,
                    doc.summary.source.as_str(),
                    doc.body
                ),
                None => {
                    return rejected(call, t!(NOT_FOUND, name = name.as_str()).to_string());
                }
            },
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
