use serde_json::{Map, Value};

use crate::{
    provider::ToolCall,
    tools::{ToolCallContext, ToolResult},
};

use super::manager_tool::{ExtensionManagerTool, rejected};

#[cfg(feature = "sandbox")]
use crate::tools::EffectOutcome;

#[cfg(feature = "sandbox")]
use super::{
    args::{optional_non_empty, parse_optional_scope},
    manager_tool::{completed, failed},
};

#[cfg(feature = "sandbox")]
impl ExtensionManagerTool {
    pub(super) async fn handle_vm_or_unknown(
        &self,
        action: &str,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        match action {
            "read_file" => self.handle_vm_read(call, args, context).await,
            "write_file" => self.handle_vm_write(call, args, context).await,
            other => rejected(call, format!("unknown extension action {other}")),
        }
    }

    async fn handle_vm_read(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "read_file requires a non-empty name".to_owned());
        };
        let Some(file) = optional_non_empty(args, "file") else {
            return rejected(call, "read_file requires a non-empty file".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        match super::vm::read_extension_file(
            &self.workspace_root,
            &self.home,
            &name,
            &file,
            scope,
            context,
        )
        .await
        {
            Ok(text) => completed(call, text, EffectOutcome::None),
            Err(message) => failed(call, message, EffectOutcome::None),
        }
    }

    async fn handle_vm_write(
        &self,
        call: &ToolCall,
        args: &Map<String, Value>,
        context: &ToolCallContext<'_>,
    ) -> ToolResult {
        let Some(name) = optional_non_empty(args, "name") else {
            return rejected(call, "write_file requires a non-empty name".to_owned());
        };
        let Some(file) = optional_non_empty(args, "file") else {
            return rejected(call, "write_file requires a non-empty file".to_owned());
        };
        let Some(content) = args.get("content").and_then(Value::as_str) else {
            return rejected(call, "write_file requires string content".to_owned());
        };
        let scope = match parse_optional_scope(args) {
            Ok(scope) => scope,
            Err(message) => return rejected(call, message),
        };
        match super::vm::write_extension_file(
            &self.workspace_root,
            &self.home,
            &name,
            &file,
            content,
            scope,
            &self.user_store,
            &self.project_store,
            context,
        )
        .await
        {
            Ok(message) => completed(call, message, EffectOutcome::Committed),
            Err(message) => failed(call, message, EffectOutcome::None),
        }
    }
}

#[cfg(not(feature = "sandbox"))]
impl ExtensionManagerTool {
    pub(super) async fn handle_vm_or_unknown(
        &self,
        action: &str,
        call: &ToolCall,
        _args: &Map<String, Value>,
        _context: &ToolCallContext<'_>,
    ) -> ToolResult {
        rejected(call, format!("unknown extension action {action}"))
    }
}
