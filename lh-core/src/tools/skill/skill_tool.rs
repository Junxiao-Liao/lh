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
        let requested = match parse_requested_skill(&call.arguments) {
            Ok(requested) => requested,
            Err(message) => return rejected(call, message),
        };
        let output = match self.load_output(requested).await {
            Ok(output) => output,
            Err(message) => return rejected(call, message),
        };
        completed(call, output)
    }
}

impl SkillTool {
    async fn load_output(&self, requested: Option<String>) -> Result<String, String> {
        let workspace_root = self.workspace_root.clone();
        let current_dir = self.current_dir.clone();
        let home = self.home.clone();
        match requested {
            None => {
                let catalog = tokio::task::spawn_blocking(move || {
                    discover(&workspace_root, current_dir.as_deref(), home.as_deref())
                })
                .await
                .unwrap_or_default();
                if catalog.is_empty() {
                    Ok(t!(strings::EMPTY).to_string())
                } else {
                    Ok(catalog
                        .summaries
                        .iter()
                        .map(|s| format!("- {} ({}): {}", s.name, s.source.as_str(), s.description))
                        .collect::<Vec<_>>()
                        .join("\n"))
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
                    Some(doc) => Ok(format!(
                        "# Skill: {} ({})\n\n{}",
                        doc.summary.name,
                        doc.summary.source.as_str(),
                        doc.body
                    )),
                    None => Err(t!(strings::NOT_FOUND, name = name.as_str()).to_string()),
                }
            }
        }
    }
}

fn parse_requested_skill(arguments: &str) -> Result<Option<String>, String> {
    let parsed: serde_json::Value = serde_json::from_str(arguments)
        .map_err(|error| t!(strings::INVALID_ARGUMENTS, detail = error.to_string()).to_string())?;
    let Some(object) = parsed.as_object() else {
        return Err(t!(
            strings::INVALID_ARGUMENTS,
            detail = t!(strings::ARG_EXPECTED_OBJECT).as_ref()
        )
        .to_string());
    };
    for key in object.keys() {
        if key != "name" {
            return Err(t!(
                strings::INVALID_ARGUMENTS,
                detail = t!(strings::ARG_UNKNOWN_KEY, key = key.as_str()).as_ref()
            )
            .to_string());
        }
    }
    match object.get("name") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(name)) if !name.trim().is_empty() => {
            Ok(Some(name.trim().to_owned()))
        }
        Some(_) => Err(t!(
            strings::INVALID_ARGUMENTS,
            detail = t!(strings::ARG_NAME_NONNULL).as_ref()
        )
        .to_string()),
    }
}

fn completed(call: &ToolCall, output: String) -> ToolResult {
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
