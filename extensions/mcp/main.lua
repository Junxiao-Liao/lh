local search_schema = {
    type = "object",
    properties = {
        query = {
            type = "string",
            description = "Search text matched against MCP tool names and descriptions.",
        },
        server = {
            type = "string",
            description = "Optional MCP server name filter.",
        },
        tool = {
            type = "string",
            description = "Optional exact MCP tool name when inspecting a single tool.",
        },
        names = {
            type = "array",
            items = { type = "string" },
            description = "Optional list of exact tool names (tool or server.tool) to inspect.",
        },
        limit = {
            type = "integer",
            description = "Maximum number of tool schemas to return (default 5, max 15).",
        },
        refresh = {
            type = "boolean",
            description = "Optional boolean to connect lazily and refresh tool catalogs before searching.",
        },
    },
    additionalProperties = false,
}

register_tool(
    "mcp_search",
    "Search cached MCP tool catalogs across configured servers and return exact JSON input schemas.",
    search_schema,
    function(args)
        local payload = type(args) == "table" and args or {}
        return mcp({
            action = "search",
            query = payload.query,
            server = payload.server,
            tool = payload.tool,
            names = payload.names,
            limit = payload.limit,
            refresh = payload.refresh,
        })
    end
)

local call_schema = {
    type = "object",
    properties = {
        server = {
            type = "string",
            description = "Name of the configured MCP server.",
        },
        tool = {
            type = "string",
            description = "Exact tool name on that MCP server.",
        },
        arguments = {
            type = "object",
            description = "JSON object matching the tool input schema.",
        },
    },
    required = { "server", "tool", "arguments" },
    additionalProperties = false,
}

register_tool(
    "mcp_call",
    "Invoke a tool on a configured MCP server with schema validation and approval gating.",
    call_schema,
    function(args)
        if type(args) ~= "table" then
            error("mcp_call requires an object argument")
        end
        return mcp({
            action = "call",
            server = args.server,
            tool = args.tool,
            arguments = args.arguments or {},
        })
    end
)

local run_schema = {
    type = "object",
    properties = {
        script = {
            type = "string",
            description = "Lua 5.4 script returning a JSON-serializable value.",
        },
        timeout_ms = {
            type = "integer",
            description = "Optional wall-clock timeout in milliseconds (default 30000, max 120000).",
        },
    },
    required = { "script" },
    additionalProperties = false,
}

register_tool(
    "mcp_run",
    "Execute a restricted Lua 5.4 script in an ephemeral 4 MiB sandbox to batch or filter MCP calls.",
    run_schema,
    function(args)
        if type(args) ~= "table" or type(args.script) ~= "string" then
            error("mcp_run requires a script string")
        end
        return mcp({
            action = "run",
            script = args.script,
            timeout_ms = args.timeout_ms,
        })
    end
)
