local max_extracted_results = 5

local function url_encode(text)
    return (text:gsub("([^%w%-_%.~])", function(ch)
        return string.format("%%%02X", string.byte(ch))
    end))
end

local function extracted_text(item)
    local extracted = type(item.extracted) == "table" and item.extracted or {}
    local text = extracted.content
    if type(text) == "string" and text ~= "" then
        return text
    end
    return nil
end

local schema = {
    type = "object",
    properties = {
        query = {
            type = "string",
            description = "Search query string",
        },
        engine = {
            type = "string",
            description = "Optional engine override (google, bing, duckduckgo, yandex, baidu, ecosia)",
        },
        limit = {
            type = "integer",
            description = "Maximum number of results to return (1..50)",
        },
        extract_markdown = {
            type = "boolean",
            description = "Whether to also return the page text of the top 5 results as markdown in content; overrides the configured default",
        },
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "openserp_search",
    "Search the web via a self-hosted OpenSERP REST API instance.",
    schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("openserp_search requires a non-empty query string")
        end
        local base_url = get_config("base_url")
        if type(base_url) ~= "string" or base_url:match("^%s*$") then
            error("search_openserp requires base_url to be configured")
        end
        local trimmed = base_url:gsub("/+$", "")
        local engine = tostring(args.engine or get_config("engine") or "google")
        local limit = math.floor(math.max(1, math.min(50, tonumber(args.limit) or tonumber(get_config("default_limit")) or 10)))
        local extract = args.extract_markdown
        if extract == nil then
            extract = get_config("extract_markdown") == true
        end
        local timeout_secs = math.floor(math.max(1, math.min(120, tonumber(get_config("timeout_secs")) or 30)))

        local url = trimmed
            .. "/"
            .. url_encode(engine)
            .. "/search?text="
            .. url_encode(query)
            .. "&limit="
            .. tostring(limit)
            .. "&extract="
            .. (extract and tostring(math.min(limit, max_extracted_results)) or "0")
        local response = fetch(url, {
            method = "GET",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Accept"] = "application/json",
            },
            max_bytes = 1048576,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("OpenSERP search failed (HTTP " .. tostring(status) .. ")")
        end
        if response.truncated then
            error("the OpenSERP reply is larger than 1 MiB; ask for fewer results or turn extract_markdown off")
        end
        local decoded = json.decode(tostring(response.body or "[]"))
        local raw_results = type(decoded) == "table" and (decoded.results or decoded) or {}
        local results = {}
        for _, item in ipairs(raw_results) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and type(item.url) == "string" and item.url ~= "" then
                results[#results + 1] = {
                    title = tostring(item.title or item.url),
                    url = item.url,
                    snippet = tostring(item.description or item.snippet or ""),
                    content = extracted_text(item),
                }
            end
        end
        return {
            engine = engine,
            results = results,
            backend = "openserp",
        }
    end,
    "web_search"
)
