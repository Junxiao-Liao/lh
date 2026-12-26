local max_results = 500
local max_pages = 500

local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("web_searcharvester requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 120))
    return trimmed, timeout_secs
end

local function request_json(method, url, payload, timeout_secs)
    local response = fetch(url, {
        method = method,
        headers = {
            ["User-Agent"] = "lh/0.7",
            ["Content-Type"] = "application/json",
            ["Accept"] = "application/json",
            ["X-Searcharvester-Client"] = "1",
        },
        optional_headers = {
            ["Authorization"] = "Bearer {{secret:secret_key}}",
            ["X-API-Key"] = "{{secret:secret_key}}",
        },
        body = payload and json.encode(payload) or nil,
        timeout_seconds = timeout_secs,
    })
    local status = tonumber(response.status) or 0
    if status < 200 or status >= 300 then
        error("Searcharvester answered HTTP " .. tostring(status) .. ": " .. tostring(response.body):sub(1, 300))
    end
    if response.truncated then
        error("the Searcharvester reply is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
    end
    local decoded = json.decode(tostring(response.body))
    return type(decoded) == "table" and decoded or {}
end

local function next_page_path(page)
    local path = type(page.pages) == "table" and page.pages.next or nil
    return type(path) == "string" and path:match("^/extract/.+$") or nil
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
            description = "Maximum number of results to return (1..500)",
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
        local asked = math.floor(math.max(1, tonumber(args.limit) or tonumber(get_config("default_limit")) or 8))
        local limit = math.min(asked, max_results)
        local decoded = request_json("POST", trimmed .. "/search", { query = query, max_results = limit }, timeout_secs)
        local raw = type(decoded.results) == "table" and decoded.results or {}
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
            note = asked > limit and "at most " .. max_results .. " results can be asked for" or nil,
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
    "Extract the main content of a URL as markdown via a self-hosted Searcharvester server.",
    fetch_schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("searcharvester_fetch requires an http:// or https:// url string")
        end
        local trimmed, timeout_secs = base_and_timeout()
        local page = request_json("POST", trimmed .. "/extract", { url = url, size = "f" }, timeout_secs)
        local title = page.title
        local final_url = page.url
        local texts = { tostring(page.content or "") }
        local next_path = next_page_path(page)
        while next_path and #texts < max_pages do
            page = request_json("GET", trimmed .. next_path, nil, timeout_secs)
            texts[#texts + 1] = tostring(page.content or "")
            next_path = next_page_path(page)
        end
        return {
            final_url = type(final_url) == "string" and final_url or url,
            backend = "searcharvester",
            title = type(title) == "string" and title ~= "" and title or nil,
            text = table.concat(texts),
            complete = next_path == nil,
            note = next_path and "more pages not read; the next page is " .. trimmed .. next_path or nil,
        }
    end,
    "web_fetch"
)
