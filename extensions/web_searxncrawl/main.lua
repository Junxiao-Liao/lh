local max_results = 500
local excerpt_characters = 300
local searcrawl_max_limit = 20

local initialize_message = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"lh","version":"0.7"}}}'
local initialized_message = '{"jsonrpc":"2.0","method":"notifications/initialized"}'

local session = nil

local function base_and_timeout()
    local base_url = get_config("base_url")
    if type(base_url) ~= "string" or base_url:match("^%s*$") then
        error("web_searxncrawl requires base_url to be configured")
    end
    local trimmed = base_url:gsub("/+$", "")
    local timeout_secs = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 120))
    return trimmed, timeout_secs
end

local function post_json(url, body, timeout_secs, extra_headers)
    local headers = {
        ["User-Agent"] = "lh/0.7",
        ["Content-Type"] = "application/json",
        ["Accept"] = "application/json, text/event-stream",
    }
    for name, value in pairs(extra_headers or {}) do
        headers[name] = value
    end
    local response = fetch(url, {
        method = "POST",
        headers = headers,
        optional_headers = {
            ["Authorization"] = "Bearer {{secret:api_key}}",
        },
        body = body,
        timeout_seconds = timeout_secs,
    })
    if response.truncated then
        error("the reply from " .. url .. " is larger than " .. #response.body // 1048576 .. " MiB; it is saved in " .. tostring(response.output_file))
    end
    return response
end

local function is_success(response)
    local status = tonumber(response.status) or 0
    return status >= 200 and status < 300
end

local function mcp_endpoint(base_url)
    if base_url:match("/mcp$") then
        return base_url
    end
    return base_url .. "/mcp"
end

local function post_message(endpoint, body, timeout_secs)
    local headers = {}
    if session then
        headers["MCP-Protocol-Version"] = session.protocol_version
        headers["Mcp-Session-Id"] = session.id
    end
    return post_json(endpoint, body, timeout_secs, headers)
end

local function find_reply(response, id)
    local body = tostring(response.body or "")
    if not tostring(response.content_type):find("text/event-stream", 1, true) then
        return json.decode(body)
    end
    local data = {}
    for line in (body:gsub("\r\n?", "\n") .. "\n\n"):gmatch("([^\n]*)\n") do
        if line ~= "" then
            data[#data + 1] = line:match("^data: ?(.*)$")
        elseif #data > 0 then
            local message = json.decode(table.concat(data, "\n"))
            if type(message) == "table" and message.id == id then
                return message
            end
            data = {}
        end
    end
    error("searxNcrawl closed the connection without a reply")
end

local function read_result(response, id)
    if not is_success(response) then
        error("searxNcrawl request failed (HTTP " .. tostring(response.status) .. ")")
    end
    local reply = find_reply(response, id)
    if type(reply.error) == "table" then
        error("searxNcrawl returned an error: " .. tostring(reply.error.message))
    end
    return type(reply.result) == "table" and reply.result or {}
end

local function open_session(endpoint, timeout_secs)
    session = nil
    local response = post_message(endpoint, initialize_message, timeout_secs)
    local result = read_result(response, 1)
    session = {
        endpoint = endpoint,
        id = response.headers["mcp-session-id"],
        protocol_version = tostring(result.protocolVersion or "2025-06-18"),
    }
    post_message(endpoint, initialized_message, timeout_secs)
end

local function call_mcp_tool(name, arguments)
    local base_url, timeout_secs = base_and_timeout()
    local endpoint = mcp_endpoint(base_url)
    local body = json.encode({
        jsonrpc = "2.0",
        id = 2,
        method = "tools/call",
        params = { name = name, arguments = arguments },
    })
    local reuses_session = session ~= nil and session.endpoint == endpoint
    if not reuses_session then
        open_session(endpoint, timeout_secs)
    end
    local response = post_message(endpoint, body, timeout_secs)
    if reuses_session and (response.status == 400 or response.status == 404) then
        open_session(endpoint, timeout_secs)
        response = post_message(endpoint, body, timeout_secs)
    end
    local result = read_result(response, 2)
    local texts = {}
    for _, block in ipairs(type(result.content) == "table" and result.content or {}) do
        if type(block) == "table" and type(block.text) == "string" then
            texts[#texts + 1] = block.text
        end
    end
    local text = table.concat(texts, "\n")
    if result.isError then
        error("searxNcrawl could not run " .. name .. ": " .. text)
    end
    local decoded = json.decode(text)
    if type(decoded) ~= "table" then
        error("searxNcrawl returned an unexpected reply for " .. name)
    end
    if decoded.error then
        error("searxNcrawl could not run " .. name .. ": " .. tostring(decoded.error))
    end
    return decoded
end

local function non_empty(text)
    if type(text) == "string" and text ~= "" then
        return text
    end
    return nil
end

local function excerpt(text)
    local stop = utf8.offset(text, excerpt_characters + 1)
    local start = stop and text:sub(1, stop - 1) or text
    return (start:gsub("%s+", " "))
end

local function search_searxncrawl(query, limit)
    local decoded = call_mcp_tool("search", { query = query, max_results = limit })
    return decoded.results, function(item)
        return {
            title = tostring(non_empty(item.title) or item.url),
            url = item.url,
            snippet = tostring(item.content or ""),
            published_at = non_empty(item.publishedDate),
        }
    end
end

local function reports_no_results(response)
    local is_json, reply = pcall(json.decode, tostring(response.body))
    return response.status == 404
        and is_json
        and type(reply) == "table"
        and type(reply.detail) == "string"
        and reply.detail ~= "Not Found"
end

local function search_searcrawl(query, limit)
    local base_url, timeout_secs = base_and_timeout()
    local response = post_json(
        base_url .. "/search",
        json.encode({ query = query, limit = limit }),
        timeout_secs
    )
    if reports_no_results(response) then
        return {}
    end
    if not is_success(response) then
        error("SearCrawl search failed (HTTP " .. tostring(response.status) .. ")")
    end
    local decoded = json.decode(tostring(response.body))
    return type(decoded) == "table" and decoded.results, function(item)
        local text = non_empty(item.markdown) or non_empty(item.content)
        return {
            title = tostring(non_empty(item.title) or item.url),
            url = item.url,
            snippet = excerpt(non_empty(item.content) or text or ""),
            content = text,
        }
    end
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
            description = "Maximum number of results to return (1..500, at most 20 from SearCrawl)",
        },
    },
    required = { "query" },
    additionalProperties = false,
}

register_tool(
    "searxncrawl_search",
    "Search the web via a self-hosted searxNcrawl or SearCrawl server. SearCrawl also returns the text of every result page in content.",
    search_schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("searxncrawl_search requires a non-empty query string")
        end
        local server = get_config("server") == "searcrawl" and "searcrawl" or "searxncrawl"
        local highest = server == "searcrawl" and searcrawl_max_limit or max_results
        local asked = math.floor(math.max(1, tonumber(args.limit) or tonumber(get_config("default_limit")) or 8))
        local limit = math.min(asked, highest)
        local search = server == "searcrawl" and search_searcrawl or search_searxncrawl
        local items, to_result = search(query, limit)
        local results = {}
        for _, item in ipairs(type(items) == "table" and items or {}) do
            if #results >= limit then
                break
            end
            if type(item) == "table" and non_empty(item.url) then
                results[#results + 1] = to_result(item)
            end
        end
        return {
            backend = server,
            results = results,
            note = asked > limit and "at most " .. highest .. " results can be asked for" or nil,
        }
    end,
    "web_search"
)

local function page_status(metadata)
    local status = math.tointeger(metadata.status_code)
    if status and (status < 300 or status >= 400) then
        return status
    end
    return nil
end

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
    "Fetch and render a URL into markdown via a self-hosted searxNcrawl server.",
    fetch_schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("searxncrawl_fetch requires an http:// or https:// url string")
        end
        local _, timeout_secs = base_and_timeout()
        local decoded = call_mcp_tool("crawl", {
            urls = { url },
            output_format = "json",
            timeout = math.max(1, timeout_secs - 5),
        })
        local page = type(decoded.documents) == "table" and decoded.documents[1]
        if type(page) ~= "table" then
            error("searxNcrawl returned no page for " .. url)
        end
        if page.status == "failed" then
            error("searxNcrawl could not crawl the page: " .. tostring(page.error_message or "unknown error"))
        end
        local metadata = type(page.metadata) == "table" and page.metadata or {}
        return {
            final_url = non_empty(page.final_url) or url,
            backend = "searxncrawl",
            status = page_status(metadata),
            title = non_empty(metadata.title),
            text = tostring(page.markdown or ""),
        }
    end,
    { role = "web_fetch", enabled_when = { server = "searxncrawl" } }
)
