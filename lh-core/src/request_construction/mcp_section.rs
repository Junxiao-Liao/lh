use crate::{
    mcp::{COMPACT_TOOL_THRESHOLD, McpServerSummary, McpToolDescriptor},
    prompts::prompt_text,
};

const MCP_SECTION: &str = include_str!("../../prompts/sections/mcp.md");

pub(crate) fn render_mcp_section(
    servers: &[McpServerSummary],
    tools: &[McpToolDescriptor],
) -> Option<String> {
    if servers.is_empty() && tools.is_empty() {
        return None;
    }
    let mut lines = vec![prompt_text(MCP_SECTION).to_owned()];
    let all_indexed = servers.iter().all(|server| server.indexed);
    if all_indexed && !tools.is_empty() && tools.len() <= COMPACT_TOOL_THRESHOLD {
        let mut sorted: Vec<&McpToolDescriptor> = tools.iter().collect();
        sorted.sort_by(|left, right| {
            left.server
                .cmp(&right.server)
                .then(left.tool.cmp(&right.tool))
        });
        for tool in sorted {
            lines.push(format!("- {}.{}: {}", tool.server, tool.tool, tool.summary));
        }
    } else {
        let mut sorted: Vec<&McpServerSummary> = servers.iter().collect();
        sorted.sort_by(|left, right| left.name.cmp(&right.name));
        for server in sorted {
            if server.indexed {
                lines.push(format!(
                    "- {} ({} tools): {} - use mcp_search to find tools",
                    server.name, server.tool_count, server.summary
                ));
            } else {
                lines.push(format!(
                    "- {} (not yet indexed): {} - use mcp_search to discover tools",
                    server.name, server.summary
                ));
            }
        }
    }
    Some(lines.join("\n"))
}
