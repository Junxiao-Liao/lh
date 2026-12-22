local ENTITY_MAP = {
    amp = "&",
    lt = "<",
    gt = ">",
    quot = '"',
    apos = "'",
    nbsp = " ",
    mdash = "--",
    ndash = "-",
    hellip = "...",
    lsquo = "'",
    rsquo = "'",
    ldquo = '"',
    rdquo = '"',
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

local function extract_title(html)
    local title = html:match("<[Tt][Ii][Tt][Ll][Ee][^>]*>(.-)</[Tt][Ii][Tt][Ll][Ee]>")
    if not title then
        return nil
    end
    title = decode_entities(title:gsub("<[^>]+>", " "))
    title = title:gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", "")
    if title == "" then
        return nil
    end
    return title
end

local function html_to_markdown(html)
    local text = html
    text = text:gsub("<!%-%-.-%-%->", " ")
    text = text:gsub("<[Ss][Cc][Rr][Ii][Pp][Tt][^>]*>.-</[Ss][Cc][Rr][Ii][Pp][Tt]>", "\n")
    text = text:gsub("<[Ss][Tt][Yy][Ll][Ee][^>]*>.-</[Ss][Tt][Yy][Ll][Ee]>", "\n")
    text = text:gsub("<[Nn][Oo][Ss][Cc][Rr][Ii][Pp][Tt][^>]*>.-</[Nn][Oo][Ss][Cc][Rr][Ii][Pp][Tt]>", "\n")
    text = text:gsub("<[Ss][Vv][Gg][^>]*>.-</[Ss][Vv][Gg]>", "\n")

    for level = 1, 6 do
        local prefix = string.rep("#", level) .. " "
        local open_pat = "<[Hh]" .. level .. "[^>]*>"
        local close_pat = "</[Hh]" .. level .. ">"
        text = text:gsub(open_pat .. "(.-)" .. close_pat, function(inner)
            return "\n\n" .. prefix .. inner .. "\n\n"
        end)
    end

    text = text:gsub("<[Aa][^>]*[Hh][Rr][Ee][Ff]%s*=%s*\"([^\"]+)\"[^>]*>(.-)</[Aa]>", function(href, label)
        local clean_label = label:gsub("<[^>]+>", " "):gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", "")
        if clean_label == "" then
            return href
        end
        if href:match("^https?://") then
            return "[" .. clean_label .. "](" .. href .. ")"
        end
        return clean_label
    end)

    text = text:gsub("<[Ll][Ii][^>]*>", "\n- ")
    text = text:gsub("<[Bb][Rr]%s*/?>", "\n")
    text = text:gsub("</[PpDdTtHh][IiRr]?[Vv]?>", "\n")
    text = text:gsub("</[Ss][Ee][Cc][Tt][Ii][Oo][Nn]>", "\n\n")
    text = text:gsub("</[Aa][Rr][Tt][Ii][Cc][Ll][Ee]>", "\n\n")
    text = text:gsub("</[Bb][Ll][Oo][Cc][Kk][Qq][Uu][Oo][Tt][Ee]>", "\n\n")
    text = text:gsub("<[^>]+>", "")
    text = decode_entities(text)

    local lines = {}
    local blank_run = 0
    for line in (text .. "\n"):gmatch("([^\r\n]*)\r?\n") do
        local trimmed = line:gsub("[ \t]+", " "):gsub("^ ", ""):gsub(" $", "")
        if trimmed == "" then
            blank_run = blank_run + 1
            if blank_run <= 1 and #lines > 0 then
                lines[#lines + 1] = ""
            end
        else
            blank_run = 0
            lines[#lines + 1] = trimmed
        end
    end
    while #lines > 0 and lines[#lines] == "" do
        lines[#lines] = nil
    end
    return table.concat(lines, "\n")
end

local function resolve_max_bytes(requested)
    local configured = tonumber(get_config("max_bytes")) or 262144
    local value = tonumber(requested) or configured
    local clamped_from = nil
    if value < 1024 then
        clamped_from = math.floor(value)
        value = 1024
    elseif value > 1048576 then
        clamped_from = math.floor(value)
        value = 1048576
    end
    return math.floor(value), clamped_from
end

local schema = {
    type = "object",
    properties = {
        url = {
            type = "string",
            description = "The http:// or https:// URL to fetch",
        },
        max_bytes = {
            type = "integer",
            description = "Optional maximum response bytes to read in memory (1024..1048576)",
        },
    },
    required = { "url" },
}

register_tool(
    "web_fetch",
    "Fetch a URL over HTTP/HTTPS and return cleaned markdown/text content.",
    schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or url:match("^%s*$") then
            error("web_fetch requires a non-empty url string")
        end

        local user_agent = get_config("user_agent")
        if type(user_agent) ~= "string" or user_agent == "" then
            user_agent = "lh-web-fetch/0.1 (+https://github.com/Junxiao-Liao/lh)"
        end

        local effective_max_bytes, max_bytes_clamped_from = resolve_max_bytes(args.max_bytes)
        local response = fetch(url, {
            method = "GET",
            headers = {
                ["User-Agent"] = user_agent,
                ["Accept"] = "text/html, text/markdown, text/plain, application/json;q=0.9, */*;q=0.5",
            },
            max_bytes = effective_max_bytes,
        })

        local content_type = tostring(response.content_type or "application/octet-stream")
        local raw_body = tostring(response.body or "")
        local is_html = content_type:lower():find("html", 1, true) ~= nil
        local title = nil
        local text = raw_body
        if is_html then
            title = extract_title(raw_body)
            text = html_to_markdown(raw_body)
        end

        local result = {
            final_url = tostring(response.final_url or url),
            status = tonumber(response.status) or 0,
            content_type = content_type,
            complete = not response.truncated,
            text = text,
        }
        if title then
            result.title = title
        end
        if max_bytes_clamped_from then
            result.note = "max_bytes clamped from "
                .. tostring(max_bytes_clamped_from)
                .. " to "
                .. tostring(effective_max_bytes)
        end
        return result
    end,
    "web_fetch"
)
