local longest_snippet = 1500

local function trimmed(text)
    return (tostring(text):gsub("^%s+", ""):gsub("%s+$", ""))
end

local function shortened(text)
    if #text <= longest_snippet then
        return text
    end
    local last = longest_snippet
    while last > 0 and (text:byte(last + 1) or 0) & 0xC0 == 0x80 do
        last = last - 1
    end
    return text:sub(1, last) .. "…"
end

local function snippet_of(value)
    if type(value) ~= "table" then
        return type(value) == "string" and shortened(trimmed(value)) or ""
    end
    local parts = {}
    for _, part in ipairs(value) do
        if type(part) == "string" then
            parts[#parts + 1] = trimmed(part)
        end
    end
    return shortened(table.concat(parts, "\n"))
end

local function text_or_nil(value)
    return type(value) == "string" and value ~= "" and value or nil
end

local function register_keyed_search(service)
    register_tool(
        service.tool,
        "Search the web with " .. service.name .. " and return ranked results (title, URL, snippet).",
        {
            type = "object",
            properties = {
                query = { type = "string", description = "Search query string" },
                limit = {
                    type = "integer",
                    description = "Maximum number of results to return (1.." .. service.most_results .. ")",
                },
            },
            required = { "query" },
            additionalProperties = false,
        },
        function(args)
            local query = type(args) == "table" and args.query or nil
            if type(query) ~= "string" or trimmed(query) == "" then
                error(service.tool .. " requires a non-empty query string")
            end
            local asked = math.floor(math.max(1, tonumber(args.limit) or tonumber(get_config("default_limit")) or 10))
            local limit = math.min(asked, service.most_results)
            local base_url = tostring(get_config("base_url")):gsub("/+$", "")
            local response = fetch(base_url .. service.path, {
                method = "POST",
                headers = {
                    ["User-Agent"] = "lh",
                    ["Content-Type"] = "application/json",
                    ["Accept"] = "application/json",
                    [service.key_header] = (service.before_key or "") .. "{{secret:api_key}}",
                },
                body = json.encode(service.question(query, limit)),
                timeout_seconds = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 60)),
            })
            local status = tonumber(response.status) or 0
            local body = tostring(response.body or "")
            if status < 200 or status >= 300 then
                error(service.name .. " refused the search (HTTP " .. status .. "): " .. body:sub(1, 500))
            end
            if response.truncated then
                error("the " .. service.name .. " reply is too large; it is saved in " .. tostring(response.output_file))
            end
            local answer = json.decode(body)
            local results = {}
            for _, found in ipairs(type(answer) == "table" and service.found(answer) or {}) do
                local result = type(found) == "table" and service.result(found) or {}
                if #results < limit and text_or_nil(result.url) then
                    results[#results + 1] = {
                        title = text_or_nil(result.title) or result.url,
                        url = result.url,
                        snippet = snippet_of(result.snippet),
                        published_at = text_or_nil(result.published_at),
                    }
                end
            end
            return {
                backend = service.name,
                results = results,
                note = asked > limit and "at most " .. service.most_results .. " results can be asked for" or nil,
            }
        end,
        "web_search"
    )
end

