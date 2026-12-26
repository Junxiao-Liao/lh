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

local function extract_mode(requested)
    if requested == "fetch" or requested == "stealthy-fetch" then
        return "fetch"
    end
    return "get"
end

local schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to fetch",
        },
        mode = {
            type = "string",
            enum = { "get", "fetch" },
            description = "Optional fetch mode override: get sends a plain HTTP request, fetch renders the page in a browser",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "scrapling_fetch",
    "Fetch a web page using local scrapling CLI with HTTP or headless browser rendering.",
    schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("scrapling_fetch requires an http:// or https:// url string")
        end
        local command = get_config("command") or "uvx --from scrapling[shell] scrapling"
        local program, argv = split_command(tostring(command))
        local mode = extract_mode(args.mode or get_config("mode"))
        local headless = get_config("headless")
        if headless == nil then
            headless = true
        end
        local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 600))

        argv[#argv + 1] = "extract"
        argv[#argv + 1] = mode
        argv[#argv + 1] = url
        argv[#argv + 1] = "{{output_file}}"
        if mode == "fetch" and not headless then
            argv[#argv + 1] = "--no-headless"
        end

        local run = exec({
            program = program,
            args = argv,
            timeout_secs = timeout_secs,
            output_file_extension = "md",
        })
        local message = tostring(run.output or "")
        if run.timed_out then
            error("scrapling was stopped after " .. timeout_secs .. " s: " .. message)
        end
        if tonumber(run.exit_code) ~= 0 then
            error("scrapling exited with code " .. tostring(run.exit_code) .. ": " .. message)
        end
        if type(run.output_file_content) ~= "string" then
            error("scrapling saved no page content: " .. message)
        end
        return {
            final_url = url,
            mode = mode,
            backend = "scrapling",
            complete = not run.output_file_truncated,
            text = run.output_file_content,
        }
    end,
    "web_fetch"
)
