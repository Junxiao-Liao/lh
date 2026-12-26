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

local schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to fetch and extract",
        },
        output_format = {
            type = "string",
            description = "Optional output format override (markdown, txt, json)",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "trafilatura_fetch",
    "Fetch and extract clean article/doc content from a URL using local trafilatura.",
    schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("trafilatura_fetch requires an http:// or https:// url string")
        end
        local command = get_config("command") or "uvx trafilatura"
        local program, argv = split_command(tostring(command))
        local format = tostring(args.output_format or get_config("output_format") or "markdown")
        local include_links = get_config("include_links")
        if include_links == nil then
            include_links = true
        end
        local include_tables = get_config("include_tables")
        if include_tables == nil then
            include_tables = true
        end
        local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 600))

        argv[#argv + 1] = "-u"
        argv[#argv + 1] = url
        argv[#argv + 1] = "--output-format"
        argv[#argv + 1] = format
        if include_links then
            argv[#argv + 1] = "--links"
        end
        if not include_tables then
            argv[#argv + 1] = "--no-tables"
        end

        local run = exec({
            program = program,
            args = argv,
            timeout_secs = timeout_secs,
        })
        if run.timed_out then
            error("trafilatura was stopped after " .. timeout_secs .. " s: " .. tostring(run.output or ""))
        end
        if tonumber(run.exit_code) ~= 0 then
            error("trafilatura exited with code " .. tostring(run.exit_code) .. ": " .. tostring(run.output or ""))
        end
        return {
            final_url = url,
            format = format,
            backend = "trafilatura",
            complete = not run.truncated,
            output_file = run.truncated and run.output_file or nil,
            text = tostring(run.output or ""),
        }
    end,
    "web_fetch"
)
