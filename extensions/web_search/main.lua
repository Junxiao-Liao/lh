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

local function resolve_timeout()
    local configured = tonumber(get_config("timeout_secs")) or 15
    if configured < 1 then
        return 1
    end
    if configured > 120 then
        return 120
    end
    return math.floor(configured)
end

local function resolve_limit(requested)
    local configured = tonumber(get_config("default_limit")) or 8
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

local function search_duckduckgo(query, limit, region)
    local url = "https://html.duckduckgo.com/html/?q="
        .. url_encode(query)
        .. "&kl="
        .. url_encode(region)
    local response = fetch(url, {
        method = "GET",
        headers = {
            ["User-Agent"] = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
            ["Accept"] = "text/html",
        },
        max_bytes = 262144,
        timeout_seconds = resolve_timeout(),
    })
    local status = tonumber(response.status) or 0
    if status < 200 or status >= 300 then
        error("Web search request failed (HTTP " .. tostring(status) .. ")")
    end

    local body = tostring(response.body or "")
    local results = {}
    local seen = {}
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

        local canonical = target_url:gsub("#.*$", "")
        if target_url:match("^https?://") and title ~= "" and not seen[canonical] then
            seen[canonical] = true
            results[#results + 1] = {
                title = title,
                url = target_url,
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
    additionalProperties = false,
}

register_tool(
    "web_search",
    "Search the web via DuckDuckGo and return deduplicated ranked results (title, URL, snippet).",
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

        local region = get_config("region")
        if type(region) ~= "string" or region:match("^%s*$") then
            region = "wt-wt"
        end

        local limit, limit_clamped_from = resolve_limit(args.limit)
        local results, warning = search_duckduckgo(effective_query, limit, region)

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
