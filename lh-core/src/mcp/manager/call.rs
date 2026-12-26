use serde_json::Value as Json;

use crate::{
    mcp::{
        error::McpError,
        protocol::{call_remote_tool, validate_tool_arguments},
        types::{McpServerConfig, McpToolCallResult, McpToolDescriptor},
    },
    tools::{Action, Decision, McpToolCallAction},
};

use super::{McpCallContext, McpClientManager, connection_pool::ConnectedServer};

struct ApprovedCall<'a> {
    server: &'a McpServerConfig,
    tool_name: &'a str,
    arguments: Json,
    read_only: bool,
}

impl ApprovedCall<'_> {
    fn can_be_sent_again_after(&self, error: &McpError) -> bool {
        match error {
            McpError::SessionRejected { .. } => true,
            McpError::ConnectionLost { request_sent, .. } => !request_sent || self.read_only,
            _ => false,
        }
    }

    fn explain(&self, error: McpError) -> McpError {
        match error {
            McpError::ConnectionLost {
                reason,
                request_sent: true,
                ..
            } if !self.read_only => McpError::CallOutcomeUnknown {
                server: self.server.name.clone(),
                tool: self.tool_name.to_owned(),
                reason,
            },
            other => other,
        }
    }
}

impl McpClientManager {
    pub async fn call_tool(
        &self,
        server_name: &str,
        tool_name: &str,
        arguments: Json,
        context: &McpCallContext<'_>,
    ) -> Result<McpToolCallResult, McpError> {
        let server = self.enabled_server(server_name).await?;
        let connected = self.ensure_connection(&server, context).await?;
        let connected = if connected.tool(&server.name, tool_name).is_ok() {
            connected
        } else {
            self.list_tools_again(&server, connected, None, context)
                .await?
        };
        let descriptor = connected.tool(&server.name, tool_name)?;
        validate_tool_arguments(server_name, tool_name, &descriptor.input_schema, &arguments)?;
        require_call_approval(descriptor, &arguments, context).await?;
        let call = ApprovedCall {
            server: &server,
            tool_name,
            arguments,
            read_only: descriptor.read_only_hint,
        };
        let outcome = match self.send_call(&call, &connected, context).await {
            Err(error) if call.can_be_sent_again_after(&error) => {
                drop(connected);
                let reconnected = self.reconnect(&server, context).await?;
                reconnected.tool(&server.name, tool_name)?;
                self.send_call(&call, &reconnected, context).await
            }
            outcome => outcome,
        };
        outcome.map_err(|error| call.explain(error))
    }

    async fn enabled_server(&self, server_name: &str) -> Result<McpServerConfig, McpError> {
        self.servers
            .get(server_name)
            .await?
            .filter(|server| server.enabled)
            .ok_or_else(|| McpError::ServerNotFound {
                name: server_name.to_owned(),
            })
    }

    async fn send_call(
        &self,
        call: &ApprovedCall<'_>,
        connected: &ConnectedServer,
        context: &McpCallContext<'_>,
    ) -> Result<McpToolCallResult, McpError> {
        let server_name = &call.server.name;
        let outcome = call_remote_tool(
            connected.transport.as_ref(),
            call.tool_name,
            call.arguments.clone(),
            context.cancel,
        )
        .await;
        match &outcome {
            Ok(_) => {
                self.connector.failed_connections.forget(server_name).await;
                self.connector.connections.mark_used(server_name).await;
            }
            Err(error @ McpError::ConnectionLost { .. }) => {
                if self
                    .connector
                    .connections
                    .discard(server_name, connected)
                    .await
                {
                    self.connector
                        .failed_connections
                        .record(server_name, call.server.config_hash(), error.to_string())
                        .await;
                }
            }
            Err(McpError::SessionRejected { .. }) => {
                self.connector
                    .connections
                    .discard(server_name, connected)
                    .await;
            }
            Err(_) => {}
        }
        outcome
    }
}

async fn require_call_approval(
    descriptor: &McpToolDescriptor,
    arguments: &Json,
    context: &McpCallContext<'_>,
) -> Result<(), McpError> {
    let action = Action::McpToolCall(McpToolCallAction {
        server: descriptor.server.clone(),
        tool: descriptor.tool.clone(),
        arguments: arguments.clone(),
        read_only_hint: descriptor.read_only_hint,
    });
    match context.authorize(&action).await? {
        Decision::Allowed { .. } => Ok(()),
        Decision::Denied { reason } => Err(McpError::ApprovalDenied { reason }),
    }
}
