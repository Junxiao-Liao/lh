local max_results = 100

local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("fetch_firecrawl requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 120))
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
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Firecrawl scrape failed (HTTP " .. tostring(status) .. ")")
        end
        if response.truncated then
            error("the Firecrawl reply is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local data = type(decoded) == "table" and type(decoded.data) == "table" and decoded.data or decoded
        local page = type(data) == "table" and data or {}
        local metadata = type(page.metadata) == "table" and page.metadata or {}
        return {
            final_url = url,
            backend = "firecrawl",
            status = math.tointeger(metadata.statusCode),
            title = type(metadata.title) == "string" and metadata.title or nil,
            text = tostring(page.markdown or page.content or page.html or ""),
        }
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
            description = "Maximum number of results to return (1..100)",
        },
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "firecrawl_search",
    "Search the web via a self-hosted Firecrawl-compatible /v1/search endpoint.",
    search_schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("firecrawl_search requires a non-empty query string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local asked = math.floor(math.max(1, tonumber(args.limit) or 8))
        local limit = math.min(asked, max_results)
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
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Firecrawl search failed (HTTP " .. tostring(status) .. ")")
        end
        if response.truncated then
            error("the Firecrawl reply is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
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
            note = asked > limit and "at most " .. max_results .. " results can be asked for" or nil,
        }
    end,
    { role = "web_search", enabled_when = { enable_search = true } }
)
