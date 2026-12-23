local function url_encode(text)
    return (text:gsub("([^%w%-_%.~])", function(ch)
        return string.format("%%%02X", string.byte(ch))
    end))
end

local function json_escape(text)
    local out = text:gsub("\\", "\\\\")
    out = out:gsub('"', '\\"')
    out = out:gsub("\b", "\\b")
    out = out:gsub("\f", "\\f")
    out = out:gsub("\n", "\\n")
    out = out:gsub("\r", "\\r")
    out = out:gsub("\t", "\\t")
    return '"' .. out .. '"'
end

local function parse_json(str)
    local pos = 1
    local len = #str

    local function skip_ws()
        local _, next_pos = str:find("^[ \t\r\n]*", pos)
        if next_pos then
            pos = next_pos + 1
        end
    end

    local parse_value

    local function parse_string()
        pos = pos + 1
        local parts = {}
        while pos <= len do
            local ch = str:sub(pos, pos)
            if ch == '"' then
                pos = pos + 1
                return table.concat(parts)
            elseif ch == "\\" then
                pos = pos + 1
                local esc = str:sub(pos, pos)
                if esc == '"' or esc == "\\" or esc == "/" then
                    parts[#parts + 1] = esc
                    pos = pos + 1
                elseif esc == "b" then
                    parts[#parts + 1] = "\b"
                    pos = pos + 1
                elseif esc == "f" then
                    parts[#parts + 1] = "\f"
                    pos = pos + 1
                elseif esc == "n" then
                    parts[#parts + 1] = "\n"
                    pos = pos + 1
                elseif esc == "r" then
                    parts[#parts + 1] = "\r"
                    pos = pos + 1
                elseif esc == "t" then
                    parts[#parts + 1] = "\t"
                    pos = pos + 1
                elseif esc == "u" then
                    local code = tonumber(str:sub(pos + 1, pos + 4), 16)
                    pos = pos + 5
                    if code then
                        local ok, ch_utf8 = pcall(utf8.char, code)
                        if ok then
                            parts[#parts + 1] = ch_utf8
                        end
                    end
                else
                    error("invalid escape sequence in JSON")
                end
            else
                local next_special = str:find('["\\]', pos)
                if not next_special then
                    error("unterminated JSON string")
                end
                parts[#parts + 1] = str:sub(pos, next_special - 1)
                pos = next_special
            end
        end
        error("unterminated JSON string")
    end

    local function parse_array()
        pos = pos + 1
        local arr = {}
        skip_ws()
        if str:sub(pos, pos) == "]" then
            pos = pos + 1
            return arr
        end
        while true do
            skip_ws()
            arr[#arr + 1] = parse_value()
            skip_ws()
            local ch = str:sub(pos, pos)
            if ch == "]" then
                pos = pos + 1
                return arr
            elseif ch == "," then
                pos = pos + 1
            else
                error("expected ',' or ']' in JSON array")
            end
        end
    end

    local function parse_object()
        pos = pos + 1
        local obj = {}
        skip_ws()
        if str:sub(pos, pos) == "}" then
            pos = pos + 1
            return obj
        end
        while true do
            skip_ws()
            if str:sub(pos, pos) ~= '"' then
                error("expected string key in JSON object")
            end
            local key = parse_string()
            skip_ws()
            if str:sub(pos, pos) ~= ":" then
                error("expected ':' in JSON object")
            end
            pos = pos + 1
            skip_ws()
            obj[key] = parse_value()
            skip_ws()
            local ch = str:sub(pos, pos)
            if ch == "}" then
                pos = pos + 1
                return obj
            elseif ch == "," then
                pos = pos + 1
            else
                error("expected ',' or '}' in JSON object")
            end
        end
    end

    parse_value = function()
        skip_ws()
        local ch = str:sub(pos, pos)
        if ch == '"' then
            return parse_string()
        elseif ch == "{" then
            return parse_object()
        elseif ch == "[" then
            return parse_array()
        elseif str:sub(pos, pos + 3) == "true" then
            pos = pos + 4
            return true
        elseif str:sub(pos, pos + 4) == "false" then
            pos = pos + 5
            return false
        elseif str:sub(pos, pos + 3) == "null" then
            pos = pos + 4
            return nil
        else
            local num = str:match("^%-?%d+%.?%d*[eE]?[+-]?%d*", pos)
            if num and num ~= "" then
                pos = pos + #num
                return tonumber(num)
            end
            error("unexpected token in JSON")
        end
    end

    return parse_value()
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
        local decoded = parse_json(tostring(response.body or "{}"))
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
            body = '{"url":' .. json_escape(url) .. "}",
            max_bytes = 1048576,
            timeout_seconds = timeout_secs,
        })
        local status = tonumber(response.status) or 0
        if status < 200 or status >= 300 then
            error("searxNcrawl fetch failed (HTTP " .. tostring(status) .. ")")
        end
        local decoded = parse_json(tostring(response.body or "{}"))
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
