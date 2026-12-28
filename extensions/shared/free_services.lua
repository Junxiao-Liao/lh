local function seconds_to_wait()
    return math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 60))
end

local function first_answer(services, ...)
    local refusals = {}
    for _, service in ipairs(services) do
        local answered, answer = pcall(service.ask, ...)
        if answered then
            return service.name, answer
        end
        local reason = tostring(answer)
        if reason:find("fetch denied for", 1, true) or reason:find("fetch interrupted", 1, true) then
            error(answer, 0)
        end
        refusals[#refusals + 1] = service.name .. ": " .. reason
    end
    error("no service answered. " .. table.concat(refusals, ". "))
end

local function call(address, tool, arguments)
    local response = fetch(address, {
        method = "POST",
        headers = {
            ["User-Agent"] = "lh",
            ["Content-Type"] = "application/json",
            ["Accept"] = "application/json, text/event-stream",
        },
        body = json.encode({
            jsonrpc = "2.0",
            id = 1,
            method = "tools/call",
            params = { name = tool, arguments = arguments },
        }),
        timeout_seconds = seconds_to_wait(),
    })
    local status = tonumber(response.status) or 0
    local body = tostring(response.body or "")
    if status < 200 or status >= 300 then
        error("HTTP " .. status .. ": " .. body:sub(1, 300))
    end
    local answer = json.decode(body:match("^data:%s*([^\r\n]+)") or body:match("\ndata:%s*([^\r\n]+)") or body)
    local result = type(answer) == "table" and answer.result or nil
    local content = type(result) == "table" and type(result.content) == "table" and result.content[1] or nil
    local text = type(content) == "table" and content.text or nil
    if type(text) ~= "string" or result.isError then
        error(type(text) == "string" and text:sub(1, 300) or "an answer without results")
    end
    return text
end

