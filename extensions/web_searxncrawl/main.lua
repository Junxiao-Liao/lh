local function url_encode(text)
    return (text:gsub("([^%w%-_%.~])", function(ch)
        return string.format("%%%02X", string.byte(ch))
    end))
end

local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("web_searxncrawl requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 45)))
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
    "searxncrawl_search",
    "Search the web via a self-hosted searxNcrawl/SearCrawl instance.",
    search_schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("searxncrawl_search requires a non-empty query string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local limit = math.floor(math.max(1, math.min(50, tonumber(args.limit) or tonumber(get_config("default_limit")) or 8)))
        local url = trimmed .. "/search?q=" .. url_encode(query) .. "&limit=" .. tostring(limit)
        local response = fetch(url, {
            method = "GET",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:api_key}}",
            },
            max_bytes = 524288,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("searxNcrawl search failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local raw = type(decoded) == "table" and (decoded.results or decoded.data or decoded) or {}
        local results = {}
        for _, item in ipairs(raw) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and type(item.url) == "string" and item.url ~= "" then
                local entry = {
                    title = tostring(item.title or item.url),
                    url = item.url,
                    snippet = tostring(item.content or item.snippet or ""),
                }
                if type(item.markdown) == "string" and item.markdown ~= "" then
                    entry.markdown = item.markdown
                end
                results[#results + 1] = entry
            end
        end
        return {
            backend = "searxncrawl",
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
            description = "The http:// or https:// URL to crawl",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "searxncrawl_fetch",
    "Fetch and render a URL into markdown via a self-hosted searxNcrawl/SearCrawl instance.",
    fetch_schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("searxncrawl_fetch requires an http:// or https:// url string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local response = fetch(trimmed .. "/crawl", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:api_key}}",
            },
            body = json.encode({ url = url }),
            max_bytes = 1048576,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("searxNcrawl fetch failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local text = ""
        if type(decoded) == "table" then
            if type(decoded.markdown) == "string" then
                text = decoded.markdown
            elseif type(decoded.content) == "string" then
                text = decoded.content
            elseif type(decoded.data) == "table" and type(decoded.data.markdown) == "string" then
                text = decoded.data.markdown
            end
        end
        return {
            final_url = url,
            backend = "searxncrawl",
            text = text,
        }
    end,
    "web_fetch"
)
