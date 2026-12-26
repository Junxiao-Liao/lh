local max_results = 500

local function url_encode(text)
    return (text:gsub("([^%w%-_%.~])", function(ch)
        return string.format("%%%02X", string.byte(ch))
    end))
end

local schema = {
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
        categories = {
            type = "string",
            description = "Optional comma-separated SearXNG categories override",
        },
        engines = {
            type = "string",
            description = "Optional comma-separated SearXNG engines override",
        },
        language = {
            type = "string",
            description = "Optional SearXNG language code override",
        },
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "searxng_search",
    "Search the web via a self-hosted SearXNG JSON API instance.",
    schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("searxng_search requires a non-empty query string")
        end
        local base_url = get_config("base_url")
        if type(base_url) ~= "string" or base_url:match("^%s*$") then
            error("search_searxng requires base_url to be configured")
        end
        local trimmed = base_url:gsub("/+$", "")
        local categories = args.categories or get_config("categories") or "general"
        local engines = args.engines or get_config("engines") or ""
        local language = args.language or get_config("language") or "auto"
        local asked = math.floor(math.max(1, tonumber(args.limit) or tonumber(get_config("default_limit")) or 10))
        local limit = math.min(asked, max_results)
        local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 60))

        local url = trimmed
            .. "/search?format=json&q="
            .. url_encode(query)
            .. "&categories="
            .. url_encode(tostring(categories))
            .. "&language="
            .. url_encode(tostring(language))
        if type(engines) == "string" and not engines:match("^%s*$") then
            url = url .. "&engines=" .. url_encode(engines)
        end

        local response = fetch(url, {
            method = "GET",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "{{secret:auth_header}}",
            },
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status == 403 then
            error("SearXNG returned HTTP 403. Enable json format under search.formats in your SearXNG settings.yml.")
        end
        if status < 200 or status >= 300 then
            error("SearXNG search failed (HTTP " .. tostring(status) .. ")")
        end

        if response.truncated then
            error("the SearXNG reply is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local raw_results = type(decoded) == "table" and type(decoded.results) == "table" and decoded.results or {}
        local results = {}
        local seen = {}
        for _, item in ipairs(raw_results) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and type(item.url) == "string" and item.url ~= "" and not seen[item.url] then
                seen[item.url] = true
                local entry = {
                    title = tostring(item.title or item.url),
                    url = item.url,
                    snippet = tostring(item.content or ""),
                }
                if type(item.publishedDate) == "string" and item.publishedDate ~= "" then
                    entry.published_at = item.publishedDate
                end
                results[#results + 1] = entry
            end
        end
        return {
            results = results,
            note = asked > limit and "at most " .. max_results .. " results can be asked for" or nil,
            backend = "searxng",
        }
    end,
    "web_search"
)
