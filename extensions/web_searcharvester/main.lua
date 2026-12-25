local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("web_searcharvester requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 30)))
    return trimmed, timeout_secs
end

local search_schema = {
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
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "searcharvester_search",
    "Search the web via a self-hosted Searcharvester Tavily-compatible /search endpoint.",
    search_schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("searcharvester_search requires a non-empty query string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local limit = math.floor(math.max(1, math.min(50, tonumber(args.limit) or tonumber(get_config("default_limit")) or 8)))
        local body = json.encode({ query = query, max_results = limit })
        local response = fetch(trimmed .. "/search", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:secret_key}}",
                ["X-API-Key"] = "{{secret:secret_key}}",
            },
            body = body,
            max_bytes = 524288,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Searcharvester search failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local raw = type(decoded) == "table" and decoded.results or {}
        local results = {}
        for _, item in ipairs(raw) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and type(item.url) == "string" and item.url ~= "" then
                results[#results + 1] = {
                    title = tostring(item.title or item.url),
                    url = item.url,
                    snippet = tostring(item.content or item.snippet or ""),
                }
            end
        end
        return {
            backend = "searcharvester",
            results = results,
        }
    end,
    "web_search"
)

local fetch_schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to extract",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "searcharvester_fetch",
    "Extract clean content from a URL via a self-hosted Searcharvester Tavily-compatible /extract endpoint.",
    fetch_schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("searcharvester_fetch requires an http:// or https:// url string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local body = json.encode({ urls = { url } })
        local response = fetch(trimmed .. "/extract", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:secret_key}}",
                ["X-API-Key"] = "{{secret:secret_key}}",
            },
            body = body,
            max_bytes = 1048576,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Searcharvester extract failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local first = type(decoded) == "table" and type(decoded.results) == "table" and decoded.results[1] or decoded
        local text = ""
        if type(first) == "table" then
            text = tostring(first.raw_content or first.content or first.markdown or "")
        end
        return {
            final_url = type(first) == "table" and tostring(first.url or url) or url,
            backend = "searcharvester",
            text = text,
        }
    end,
    "web_fetch"
)
