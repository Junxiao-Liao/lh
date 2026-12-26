local schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to crawl",
        },
        cache_mode = {
            type = "string",
            description = "Optional cache mode override (enabled, bypass, disabled)",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

local function page_status(result)
    local status = math.tointeger(result.redirected_status_code) or math.tointeger(result.status_code)
    if status and status >= 300 and status < 400 then
        return nil
    end
    return status
end

register_tool(
    "crawl4ai_fetch",
    "Fetch and render a web page into markdown via a self-hosted Crawl4AI server.",
    schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("crawl4ai_fetch requires an http:// or https:// url string")
        end
        local base_url = get_config("base_url")
        if type(base_url) ~= "string" or base_url:match("^%s*$") then
            error("fetch_crawl4ai requires base_url to be configured")
        end
        local trimmed = base_url:gsub("/+$", "")
        local cache_mode = tostring(args.cache_mode or get_config("cache_mode") or "enabled")
        local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 120))

        local body = json.encode({
            urls = { url },
            crawler_config = {
                type = "CrawlerRunConfig",
                params = { cache_mode = cache_mode },
            },
        })
        local response = fetch(trimmed .. "/crawl", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh/0.7",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
            },
            optional_headers = {
                ["Authorization"] = "Bearer {{secret:api_token}}",
            },
            body = body,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("Crawl4AI request failed (HTTP " .. tostring(status) .. ")")
        end
        if response.truncated then
            error("the Crawl4AI reply is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
        end
        local decoded = json.decode(tostring(response.body or "{}"))
        local first = type(decoded) == "table" and type(decoded.results) == "table" and decoded.results[1] or decoded
        if type(first) == "table" and first.success == false then
            error("Crawl4AI could not crawl the page: " .. tostring(first.error_message or "unknown error"))
        end
        local markdown = ""
        if type(first) == "table" then
            if type(first.markdown) == "string" then
                markdown = first.markdown
            elseif type(first.markdown) == "table" and type(first.markdown.raw_markdown) == "string" then
                markdown = first.markdown.raw_markdown
            elseif type(first.markdown_v2) == "table" and type(first.markdown_v2.raw_markdown) == "string" then
                markdown = first.markdown_v2.raw_markdown
            elseif type(first.html) == "string" then
                markdown = first.html
            end
        end
        return {
            final_url = type(first) == "table" and tostring(first.url or url) or url,
            backend = "crawl4ai",
            status = type(first) == "table" and page_status(first) or nil,
            text = markdown,
        }
    end,
    "web_fetch"
)
