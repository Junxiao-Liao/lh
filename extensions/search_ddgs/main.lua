local function split_command(text)
    local parts = {}
    for token in text:gmatch("%S+") do
        parts[#parts + 1] = token
    end
    if #parts == 0 then
        error("command must not be empty")
    end
    local program = parts[1]
    local base_args = {}
    for i = 2, #parts do
        base_args[#base_args + 1] = parts[i]
    end
    return program, base_args
end

local function parse_results(content, message, limit)
    if type(content) ~= "string" then
        if message:find("No results found", 1, true) then
            return {}
        end
        error("ddgs returned no results file: " .. message)
    end
    local decoded = json.decode(content)
    local results = {}
    for _, item in ipairs(type(decoded) == "table" and decoded or {}) do
        if #results >= limit then
            break
        end
        if type(item) == "table" and type(item.href) == "string" and item.href ~= "" then
            results[#results + 1] = {
                title = tostring(item.title or item.href),
                url = item.href,
                snippet = tostring(item.body or ""),
            }
        end
    end
    return results
end

local schema = {
    type = "object",
    properties = {
        query = {
            type = "string",
            description = "Search query string",
        },
        limit = {
            type = "integer",
            description = "Maximum number of results to return (1..50)",
        },
        backend = {
            type = "string",
            description = "Optional DDGS backend override",
        },
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "ddgs_search",
    "Search the web using the local ddgs CLI without a running server.",
    schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("ddgs_search requires a non-empty query string")
        end
        local command = get_config("command") or "uvx ddgs"
        local program, argv = split_command(tostring(command))
        local backend = tostring(args.backend or get_config("backend") or "auto")
        local region = tostring(get_config("region") or "wt-wt")
        local safesearch = tostring(get_config("safesearch") or "moderate")
        local limit = math.floor(math.max(1, math.min(50, tonumber(args.limit) or tonumber(get_config("default_limit")) or 10)))
        local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 20)))

        argv[#argv + 1] = "text"
        argv[#argv + 1] = "-q"
        argv[#argv + 1] = query
        argv[#argv + 1] = "-b"
        argv[#argv + 1] = backend
        argv[#argv + 1] = "-r"
        argv[#argv + 1] = region
        argv[#argv + 1] = "-s"
        argv[#argv + 1] = safesearch
        argv[#argv + 1] = "-m"
        argv[#argv + 1] = tostring(limit)
        argv[#argv + 1] = "-o"
        argv[#argv + 1] = "{{output_file}}"

        local run = exec({
            program = program,
            args = argv,
            timeout_secs = timeout_secs,
            output_file_extension = "json",
        })
        local message = tostring(run.output or "")
        if tonumber(run.exit_code) ~= 0 then
            error("ddgs exited with code " .. tostring(run.exit_code) .. ": " .. message)
        end
        return {
            backend = "ddgs",
            results = parse_results(run.output_file_content, message, limit),
        }
    end,
    "web_search"
)
