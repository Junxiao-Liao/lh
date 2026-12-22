local ENTITY_MAP = {
    amp = "&",
    lt = "<",
    gt = ">",
    quot = '"',
    apos = "'",
    nbsp = " ",
}

local function decode_entities(text)
    local out = text:gsub("&#[xX](%x+);", function(hex)
        local code = tonumber(hex, 16)
        if code and code >= 32 and code <= 0x10FFFF then
            local ok, ch = pcall(utf8.char, code)
            if ok then
                return ch
            end
        end
        return " "
    end)
    out = out:gsub("&#(%d+);", function(dec)
        local code = tonumber(dec, 10)
        if code and code >= 32 and code <= 0x10FFFF then
            local ok, ch = pcall(utf8.char, code)
            if ok then
                return ch
            end
        end
        return " "
    end)
    out = out:gsub("&([%a]+);", function(name)
        return ENTITY_MAP[name:lower()] or ("&" .. name .. ";")
    end)
    return out
end

local function url_encode(text)
    return (text:gsub("([^%w%-_%.~])", function(ch)
        return string.format("%%%02X", string.byte(ch))
    end))
end

local function url_decode(text)
    local unplus = text:gsub("%+", " ")
    return (unplus:gsub("%%(%x%x)", function(hex)
        return string.char(tonumber(hex, 16))
    end))
end

local function clean_html_text(fragment)
    local text = fragment:gsub("<[^>]+>", " ")
    text = decode_entities(text)
    return (text:gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", ""))
end

local function unwrap_ddg_url(href)
    local decoded_href = decode_entities(href)
    if decoded_href:sub(1, 2) == "//" then
        decoded_href = "https:" .. decoded_href
    end
    local uddg = decoded_href:match("[?&]uddg=([^&]+)")
    if uddg then
        return url_decode(uddg)
    end
    return decoded_href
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
                    local hex = str:sub(pos + 1, pos + 4)
                    local code = tonumber(hex, 16)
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
            error("unexpected token in JSON at position " .. tostring(pos))
        end
    end

    return parse_value()
end

local function search_searxng(base_url, query, limit)
    local trimmed = base_url:gsub("/+$", "")
    local url = trimmed .. "/search?format=json&q=" .. url_encode(query)
    local response = fetch(url, {
        method = "GET",
        headers = {
            ["User-Agent"] = "lh-web-search/0.1 (+https://github.com/Junxiao-Liao/lh)",
            ["Accept"] = "application/json",
        },
        max_bytes = 262144,
    })
    if tonumber(response.status) < 200 or tonumber(response.status) >= 300 then
        error("Web search request failed (HTTP " .. tostring(response.status) .. ")")
    end
    local decoded = parse_json(tostring(response.body or "{}"))
    local raw_results = type(decoded) == "table" and type(decoded.results) == "table" and decoded.results or {}
    local results = {}
    for _, item in ipairs(raw_results) do
        if #results >= limit then
            break
        end
        if type(item) == "table" and type(item.url) == "string" and item.url ~= "" then
            local entry = {
                url = item.url,
                title = tostring(item.title or item.url),
                snippet = tostring(item.content or ""),
            }
            if type(item.publishedDate) == "string" and item.publishedDate ~= "" then
                entry.published_at = item.publishedDate
            end
            results[#results + 1] = entry
        end
    end
    return results, nil
end

local function looks_like_bot_challenge(status, body)
    if status == 202 or status == 403 or status == 429 then
        return true
    end
    local lower = body:lower()
    return lower:find("anomaly-modal", 1, true) ~= nil
        or lower:find("bots use duckduckgo", 1, true) ~= nil
        or lower:find("confirm you are human", 1, true) ~= nil
        or lower:find("captcha", 1, true) ~= nil
end

local function search_duckduckgo(query, limit)
    local url = "https://html.duckduckgo.com/html/?q=" .. url_encode(query)
    local response = fetch(url, {
        method = "GET",
        headers = {
            ["User-Agent"] = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
            ["Accept"] = "text/html",
        },
        max_bytes = 262144,
    })
    local status = tonumber(response.status) or 0
    if status < 200 or status >= 300 then
        error("Web search request failed (HTTP " .. tostring(status) .. ")")
    end

    local body = tostring(response.body or "")
    local results = {}
    local search_pos = 1

    while #results < limit do
        local a_start, a_end, attrs, inner = body:find('<a%s+([^>]*result__a[^>]*)>(.-)</a>', search_pos)
        if not a_start then
            break
        end
        search_pos = a_end + 1

        local href = attrs:match('href%s*=%s*"([^"]+)"') or attrs:match("href%s*=%s*'([^']+)'")
        local target_url = href and unwrap_ddg_url(href) or ""
        local title = clean_html_text(inner)

        local next_result = body:find('class%s*=%s*"[^"]*result__a', search_pos) or #body
        local window = body:sub(search_pos, next_result)
        local snippet_raw = window:match('class%s*=%s*"[^"]*result__snippet[^"]*"[^>]*>(.-)</[a-zA-Z]+>') or ""
        local snippet = clean_html_text(snippet_raw)

        if target_url:match("^https?://") and title ~= "" then
            results[#results + 1] = {
                url = target_url,
                title = title,
                snippet = snippet,
            }
        end
    end

    local warning = nil
    if #results == 0 and looks_like_bot_challenge(status, body) then
        warning = "Web search request was blocked by an anti-bot challenge (HTTP "
            .. tostring(status)
            .. ")."
    end

    return results, warning
end

local function resolve_limit(requested)
    local configured = tonumber(get_config("default_limit")) or 5
    local value = tonumber(requested) or configured
    local clamped_from = nil
    if value < 1 then
        clamped_from = math.floor(value)
        value = 1
    elseif value > 20 then
        clamped_from = math.floor(value)
        value = 20
    end
    return math.floor(value), clamped_from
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
            description = "Maximum number of results to return (1..20)",
        },
        scope = {
            type = "string",
            description = "Optional search scope hint (for example a domain or topic)",
        },
    },
    required = { "query" },
}

register_tool(
    "web_search",
    "Search the web and return ranked results (title, URL, snippet).",
    schema,
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("web_search requires a non-empty query string")
        end

        local scope = type(args.scope) == "string" and args.scope:gsub("^%s+", ""):gsub("%s+$", "") or ""
        local effective_query = query
        if scope ~= "" and scope ~= "web" and not query:find(scope, 1, true) then
            effective_query = query .. " " .. scope
        end

        local limit, limit_clamped_from = resolve_limit(args.limit)
        local searxng = get_config("searxng_url")
        local results, warning
        if type(searxng) == "string" and not searxng:match("^%s*$") then
            results, warning = search_searxng(searxng, effective_query, limit)
        else
            results, warning = search_duckduckgo(effective_query, limit)
        end

        local output = {
            scope = scope ~= "" and scope or "web",
            exhaustive = false,
            results = results,
        }
        if warning then
            output.warning = warning
        end
        if limit_clamped_from then
            output.note = "limit clamped from "
                .. tostring(limit_clamped_from)
                .. " to "
                .. tostring(limit)
        end
        return output
    end,
    "web_search"
)
