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
    laquo = "<<",
    raquo = ">>",
    copy = "(c)",
    reg = "(r)",
    middot = ".",
    bull = "*",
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

local function trim(text)
    return (text:gsub("^%s+", ""):gsub("%s+$", ""))
end

local function collapse_ws(text)
    return trim((text:gsub("%s+", " ")))
end

local function extract_title(html)
    local title = html:match("<[Tt][Ii][Tt][Ll][Ee][^>]*>(.-)</[Tt][Ii][Tt][Ll][Ee]>")
    if not title then
        return nil
    end
    title = collapse_ws(decode_entities(title:gsub("<[^>]+>", " ")))
    if title == "" then
        return nil
    end
    return title
end

local function strip_tag_block(text, tag)
    local pat = "<" .. tag .. "%f[%s>][^>]*>.-</" .. tag .. "%s*>"
    local lower = text:lower()
    local parts = {}
    local pos = 1
    while true do
        local s, e = lower:find(pat, pos)
        if not s then
            parts[#parts + 1] = text:sub(pos)
            break
        end
        parts[#parts + 1] = text:sub(pos, s - 1)
        parts[#parts + 1] = "\n"
        pos = e + 1
    end
    return table.concat(parts)
end

local function extract_main_region(html)
    local lower = html:lower()
    for _, tag in ipairs({ "article", "main" }) do
        local open_s, open_e = lower:find("<" .. tag .. "%f[%s>][^>]*>")
        if open_s then
            local close_s = lower:find("</" .. tag .. "%s*>", open_e + 1)
            if close_s and (close_s - open_e) > 200 then
                return html:sub(open_e + 1, close_s - 1)
            end
        end
    end
    local body_s, body_e = lower:find("<body%f[%s>][^>]*>")
    if body_s then
        local body_close = lower:find("</body%s*>", body_e + 1)
        if body_close then
            return html:sub(body_e + 1, body_close - 1)
        end
    end
    return html
end

local function convert_table(fragment)
    local rows = {}
    local lower = fragment:lower()
    local pos = 1
    while true do
        local tr_s, tr_e = lower:find("<tr%f[%s>][^>]*>", pos)
        if not tr_s then
            break
        end
        local tr_cs, tr_ce = lower:find("</tr>", tr_e + 1)
        if not tr_cs then
            break
        end
        local row_html = fragment:sub(tr_e + 1, tr_cs - 1)
        local row_lower = row_html:lower()
        local cells = {}
        local cpos = 1
        while true do
            local cs, ce, tag = row_lower:find("<(t[dh])%f[%s>][^>]*>", cpos)
            if not cs then
                break
            end
            local ccs, cce = row_lower:find("</" .. tag .. ">", ce + 1)
            if not ccs then
                break
            end
            local cell = collapse_ws(decode_entities(row_html:sub(ce + 1, ccs - 1):gsub("<[^>]+>", " ")))
            cells[#cells + 1] = cell:gsub("|", "\\|")
            cpos = cce + 1
        end
        if #cells > 0 then
            rows[#rows + 1] = "| " .. table.concat(cells, " | ") .. " |"
            if #rows == 1 then
                local sep = {}
                for _ = 1, #cells do
                    sep[#sep + 1] = "---"
                end
                rows[#rows + 1] = "| " .. table.concat(sep, " | ") .. " |"
            end
        end
        pos = tr_ce + 1
    end
    if #rows == 0 then
        return "\n"
    end
    return "\n\n" .. table.concat(rows, "\n") .. "\n\n"
end

local function html_to_markdown(html)
    local text = html:gsub("<!%-%-.-%-%->", " ")
    text = extract_main_region(text)
    for _, tag in ipairs({ "script", "style", "noscript", "svg", "nav", "header", "footer", "aside" }) do
        text = strip_tag_block(text, tag)
    end

    local code_blocks = {}
    text = text:gsub("<[Pp][Rr][Ee][^>]*>%s*<[Cc][Oo][Dd][Ee][^>]*>(.-)</[Cc][Oo][Dd][Ee]>%s*</[Pp][Rr][Ee]>", function(code)
        local idx = #code_blocks + 1
        local decoded = decode_entities(code:gsub("<[^>]+>", ""))
        code_blocks[idx] = "\n\n```\n" .. trim(decoded) .. "\n```\n\n"
        return "\0CODEBLOCK" .. tostring(idx) .. "\0"
    end)
    text = text:gsub("<[Pp][Rr][Ee][^>]*>(.-)</[Pp][Rr][Ee]>", function(code)
        local idx = #code_blocks + 1
        local decoded = decode_entities(code:gsub("<[^>]+>", ""))
        code_blocks[idx] = "\n\n```\n" .. trim(decoded) .. "\n```\n\n"
        return "\0CODEBLOCK" .. tostring(idx) .. "\0"
    end)

    local tables = {}
    text = text:gsub("<[Tt][Aa][Bb][Ll][Ee][^>]*>(.-)</[Tt][Aa][Bb][Ll][Ee]>", function(tbl)
        local idx = #tables + 1
        tables[idx] = convert_table(tbl)
        return "\0TABLEBLOCK" .. tostring(idx) .. "\0"
    end)

    for level = 1, 6 do
        local prefix = string.rep("#", level) .. " "
        local open_pat = "<[Hh]" .. level .. "%f[%s>][^>]*>"
        local close_pat = "</[Hh]" .. level .. "%s*>"
        text = text:gsub(open_pat .. "(.-)" .. close_pat, function(inner)
            return "\n\n" .. prefix .. collapse_ws(inner:gsub("<[^>]+>", " ")) .. "\n\n"
        end)
    end

    text = text:gsub("<[Aa][^>]*[Hh][Rr][Ee][Ff]%s*=%s*\"([^\"]+)\"[^>]*>(.-)</[Aa]>", function(href, label)
        local clean_label = collapse_ws(label:gsub("<[^>]+>", " "))
        if clean_label == "" then
            return href
        end
        if href:match("^https?://") then
            return "[" .. clean_label .. "](" .. href .. ")"
        end
        return clean_label
    end)
    text = text:gsub("<[Aa][^>]*[Hh][Rr][Ee][Ff]%s*=%s*'([^']+)'[^>]*>(.-)</[Aa]>", function(href, label)
        local clean_label = collapse_ws(label:gsub("<[^>]+>", " "))
        if clean_label == "" then
            return href
        end
        if href:match("^https?://") then
            return "[" .. clean_label .. "](" .. href .. ")"
        end
        return clean_label
    end)

    text = text:gsub("<[Cc][Oo][Dd][Ee][^>]*>(.-)</[Cc][Oo][Dd][Ee]>", function(inner)
        local clean = collapse_ws(inner:gsub("<[^>]+>", ""))
        if clean == "" then
            return ""
        end
        return "`" .. clean .. "`"
    end)
    text = text:gsub("<[Ss][Tt][Rr][Oo][Nn][Gg][^>]*>(.-)</[Ss][Tt][Rr][Oo][Nn][Gg]>", "**%1**")
    text = text:gsub("<[Bb]%f[%s>][^>]*>(.-)</[Bb]>", "**%1**")
    text = text:gsub("<[Ee][Mm]%f[%s>][^>]*>(.-)</[Ee][Mm]>", "*%1*")
    text = text:gsub("<[Ii]%f[%s>][^>]*>(.-)</[Ii]>", "*%1*")
    text = text:gsub("<[Hh][Rr]%s*/?>", "\n\n---\n\n")
    text = text:gsub("<[Bb][Ll][Oo][Cc][Kk][Qq][Uu][Oo][Tt][Ee][^>]*>", "\n\n> ")
    text = text:gsub("</[Bb][Ll][Oo][Cc][Kk][Qq][Uu][Oo][Tt][Ee]>", "\n\n")
    text = text:gsub("<[Ll][Ii][^>]*>", "\n- ")
    text = text:gsub("<[Bb][Rr]%s*/?>", "\n")
    text = text:gsub("</[Pp]>", "\n\n")
    text = text:gsub("</[Dd][Ii][Vv]>", "\n")
    text = text:gsub("</[Ss][Ee][Cc][Tt][Ii][Oo][Nn]>", "\n\n")
    text = text:gsub("</[Aa][Rr][Tt][Ii][Cc][Ll][Ee]>", "\n\n")
    text = text:gsub("</[Uu][Ll]>", "\n")
    text = text:gsub("</[Oo][Ll]>", "\n")
    text = text:gsub("<[^>]+>", "")
    text = decode_entities(text)

    text = text:gsub("\0CODEBLOCK(%d+)\0", function(idx)
        return code_blocks[tonumber(idx)] or ""
    end)
    text = text:gsub("\0TABLEBLOCK(%d+)\0", function(idx)
        return tables[tonumber(idx)] or ""
    end)

    local lines = {}
    local blank_run = 0
    local in_code = false
    for line in (text .. "\n"):gmatch("([^\r\n]*)\r?\n") do
        if line:match("^```") then
            in_code = not in_code
            blank_run = 0
            lines[#lines + 1] = line
        elseif in_code then
            lines[#lines + 1] = line
        else
            local normalized = trim((line:gsub("[ \t]+", " ")))
            if normalized == "" then
                blank_run = blank_run + 1
                if blank_run <= 1 and #lines > 0 then
                    lines[#lines + 1] = ""
                end
            else
                blank_run = 0
                lines[#lines + 1] = normalized
            end
        end
    end
    while #lines > 0 and lines[#lines] == "" do
        lines[#lines] = nil
    end
    return table.concat(lines, "\n")
end

local function resolve_max_bytes(requested)
    local configured = tonumber(get_config("max_bytes")) or 524288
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

local function resolve_timeout()
    local configured = tonumber(get_config("timeout_secs")) or 20
    if configured < 1 then
        return 1
    end
    if configured > 120 then
        return 120
    end
    return math.floor(configured)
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
    additionalProperties = false,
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
            user_agent = "lh/0.7"
        end

        local extract_md = get_config("extract_markdown")
        if extract_md == nil then
            extract_md = true
        end

        local effective_max_bytes, max_bytes_clamped_from = resolve_max_bytes(args.max_bytes)
        local response = fetch(url, {
            method = "GET",
            headers = {
                ["User-Agent"] = user_agent,
                ["Accept"] = "text/markdown, text/html, text/plain, application/json;q=0.9, */*;q=0.5",
            },
            max_bytes = effective_max_bytes,
            timeout_seconds = resolve_timeout(),
        })

        local content_type = tostring(response.content_type or "application/octet-stream")
        local raw_body = tostring(response.body or "")
        local is_html = content_type:lower():find("html", 1, true) ~= nil
        local title = nil
        local text = raw_body
        if is_html then
            title = extract_title(raw_body)
            if extract_md then
                text = html_to_markdown(raw_body)
            end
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
