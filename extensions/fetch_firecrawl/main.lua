local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("fetch_firecrawl requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 45)))
    return trimmed, timeout_secs
end

local fetch_schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to scrape",
        },
        only_main_content = {
            type = "boolean",
            description = "Optional override to return only main content",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "firecrawl_fetch",
    "Scrape a URL into markdown via a self-hosted Firecrawl or Crawlit-compatible API.",
    fetch_schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("firecrawl_fetch requires an http:// or https:// url string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local only_main = args.only_main_content
        if only_main == nil then
            only_main = get_config("only_main_content")
            if only_main == nil then
                only_main = true
            end
        end
        local body = json.encode({
            url = url,
            formats = { "markdown" },
            onlyMainContent = only_main == true,
        })
        local response = fetch(trimmed .. "/v1/scrape", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:api_key}}",
            },
            body = body,
            max_bytes = 1048576,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Firecrawl scrape failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local data = type(decoded) == "table" and type(decoded.data) == "table" and decoded.data or decoded
        local text = ""
        local title = nil
        if type(data) == "table" then
            text = tostring(data.markdown or data.content or data.html or "")
            if type(data.metadata) == "table" and type(data.metadata.title) == "string" then
                title = data.metadata.title
            end
        end
        local result = {
            final_url = url,
            backend = "firecrawl",
            text = text,
        }
        if title then
            result.title = title
        end
        return result
    end,
    "web_fetch"
)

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
    "firecrawl_search",
    "Search the web via a self-hosted Firecrawl-compatible /v1/search endpoint when enable_search is true.",
    search_schema,
    function(args)
        if get_config("enable_search") ~= true then
            error("firecrawl_search is disabled; enable ext.fetch_firecrawl.enable_search in /config or lh ext config fetch_firecrawl --set enable_search=true")
        end
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("firecrawl_search requires a non-empty query string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local limit = math.floor(math.max(1, math.min(50, tonumber(args.limit) or 8)))
        local body = json.encode({ query = query, limit = limit })
        local response = fetch(trimmed .. "/v1/search", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:api_key}}",
            },
            body = body,
            max_bytes = 524288,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Firecrawl search failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local raw = type(decoded) == "table" and (decoded.data or decoded.results) or {}
        local results = {}
        for _, item in ipairs(raw) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and type(item.url) == "string" and item.url ~= "" then
                results[#results + 1] = {
                    title = tostring(item.title or item.url),
                    url = item.url,
                    snippet = tostring(item.description or item.snippet or ""),
                }
            end
        end
        return {
            backend = "firecrawl",
            results = results,
        }
    end,
    "web_search"
)
