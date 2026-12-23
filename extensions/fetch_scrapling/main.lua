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
            description = "The http:// or https:// URL to fetch",
        },
        mode = {
            type = "string",
            description = "Optional fetch mode override (get, fetch, stealthy-fetch)",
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
        local command = get_config("command") or "uvx --from scrapling scrapling"
        local program, argv = split_command(tostring(command))
        local mode = tostring(args.mode or get_config("mode") or "get")
        local headless = get_config("headless")
        if headless == nil then
            headless = true
        end
        local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 45)))

        argv[#argv + 1] = "extract"
        argv[#argv + 1] = mode
        argv[#argv + 1] = url
        if mode ~= "get" and not headless then
            argv[#argv + 1] = "--no-headless"
        end

        local run = exec({
            program = program,
            args = argv,
            timeout_secs = timeout_secs,
        })
        if tonumber(run.exit_code) ~= 0 then
            error("scrapling exited with code " .. tostring(run.exit_code) .. ": " .. tostring(run.output or ""))
        end
        return {
            final_url = url,
            mode = mode,
            backend = "scrapling",
            text = tostring(run.output or ""),
        }
    end,
    "web_fetch"
)
