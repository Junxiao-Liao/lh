local NAMED_CHARACTERS = {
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
    shy = "",
    zwnj = "",
}

local OTHER_NAMED_CHARACTERS = [[
euro=€ pound=£ yen=¥ cent=¢ sect=§ para=¶ deg=° plusmn=± times=× divide=÷ micro=µ trade=™
larr=← rarr=→ uarr=↑ darr=↓ harr=↔ rArr=⇒ hArr=⇔ le=≤ ge=≥ ne=≠ asymp=≈ minus=− infin=∞ sum=∑ radic=√
frac12=½ frac14=¼ frac34=¾ sup1=¹ sup2=² sup3=³ iexcl=¡ iquest=¿ check=✓
alpha=α beta=β gamma=γ delta=δ epsilon=ε lambda=λ mu=μ pi=π sigma=σ omega=ω Delta=Δ Sigma=Σ Omega=Ω
agrave=à aacute=á acirc=â atilde=ã auml=ä aring=å aelig=æ ccedil=ç egrave=è eacute=é ecirc=ê euml=ë
igrave=ì iacute=í icirc=î iuml=ï ntilde=ñ ograve=ò oacute=ó ocirc=ô otilde=õ ouml=ö oslash=ø oelig=œ
ugrave=ù uacute=ú ucirc=û uuml=ü yacute=ý szlig=ß
Agrave=À Aacute=Á Acirc=Â Atilde=Ã Auml=Ä Aring=Å AElig=Æ Ccedil=Ç Egrave=È Eacute=É Ecirc=Ê Euml=Ë
Igrave=Ì Iacute=Í Icirc=Î Iuml=Ï Ntilde=Ñ Ograve=Ò Oacute=Ó Ocirc=Ô Otilde=Õ Ouml=Ö Oslash=Ø OElig=Œ Ugrave=Ù Uacute=Ú Ucirc=Û Uuml=Ü
]]
for name, character in OTHER_NAMED_CHARACTERS:gmatch("(%w+)=(%S+)") do
    NAMED_CHARACTERS[name] = character
end

local function names(list)
    local set = {}
    for name in list:gmatch("%S+") do
        set[name] = true
    end
    return set
end

local TEXT_ONLY = names("script style title textarea")
local SKIPPED = names("head script style noscript template title svg nav aside")
local SKIPPED_OUTSIDE_THE_CONTENT = names("header footer")
local BLOCKS = names([[
address article blockquote body dd details div dl dt fieldset figcaption figure footer form header
main ol p section summary table tbody td th thead tr ul
]])
local MARKS = { strong = "**", b = "**", em = "*", i = "*" }
local CELL_ENDS = names("td th tr tbody thead tfoot")
local SHORTEST_CONTENT = 200

local function decode_entities(text)
    return (text:gsub("&(#?%w+);", function(name)
        local digits = name:match("^#[xX](%x+)$")
        local code = digits and tonumber(digits, 16) or tonumber(name:match("^#(%d+)$") or "", 10)
        if code then
            local is_text = code >= 32 or code == 9 or code == 10 or code == 13
            local is_character = code <= 0x10FFFF and (code < 0xD800 or code > 0xDFFF)
            return is_text and is_character and utf8.char(code) or " "
        end
        return NAMED_CHARACTERS[name] or NAMED_CHARACTERS[name:lower()]
    end))
end

local function trim(text)
    return (text:gsub("^%s+", ""):gsub("%s+$", ""))
end

local function collapse_ws(text)
    return trim((text:gsub("%s+", " ")))
end

local function end_of_tag(html, start)
    local position = start
    while true do
        local found = html:find("[>\"']", position)
        if not found then
            return html:find(">", start, true)
        end
        local character = html:sub(found, found)
        if character == ">" then
            return found
        end
        local is_value = html:sub(start, found - 1):match("=%s*$") ~= nil
        local closing = is_value and html:find(character, found + 1, true) or found
        if not closing then
            return html:find(">", start, true)
        end
        position = closing + 1
    end
end

local function read_parts(html)
    local lower = html:lower()
    local parts = {}
    local open = {}
    local position = 1

    local function add_text(first, last)
        if last >= first then
            parts[#parts + 1] = { text = html:sub(first, last), at = first }
        end
    end

    local function add_tag(name, is_closing, first, last)
        local index = #parts + 1
        local same = open[name] or {}
        open[name] = same
        parts[index] = { name = name, is_closing = is_closing, at = first, after = last + 1 }
        if is_closing then
            local opening = table.remove(same)
            if opening then
                parts[opening].closing = index
            end
        elseif name ~= "svg" or html:sub(last - 1, last - 1) ~= "/" then
            same[#same + 1] = index
        end
    end

    while true do
        local start = html:find("<[%a/!?]", position)
        if not start then
            add_text(position, #html)
            return parts
        end
        add_text(position, start - 1)
        if html:sub(start, start + 3) == "<!--" then
            local _, last = html:find("-->", start + 4, true)
            position = (last or #html) + 1
        else
            local slash, name = lower:match("^<(/?)(%a[%w:-]*)", start)
            local last = end_of_tag(html, start + 1)
            if not last then
                return parts
            end
            position = last + 1
            if name then
                add_tag(name, slash == "/", start, last)
                if slash == "" and TEXT_ONLY[name] then
                    local closing = lower:find("</" .. name .. "%f[%s/>]", position)
                    if closing then
                        add_text(position, closing - 1)
                        position = closing
                    end
                end
            end
        end
    end
end

local function text_between(parts, first, last)
    local texts = {}
    for index = first, last do
        local part = parts[index]
        if part.text then
            texts[#texts + 1] = part.text
        elseif part.name == "br" then
            texts[#texts + 1] = "\n"
        end
    end
    return decode_entities(table.concat(texts))
end

local function extract_title(parts)
    local index = 1
    while index <= #parts do
        local part = parts[index]
        if part.name == "title" and part.closing then
            local title = collapse_ws(text_between(parts, index, part.closing))
            return title ~= "" and title or nil
        end
        index = (SKIPPED[part.name] and part.name ~= "head" and part.closing or index) + 1
    end
    return nil
end

local function content_range(parts)
    local found = { article = {}, main = {}, body = {} }
    local ends = { article = 0, main = 0, body = 0 }
    for index, part in ipairs(parts) do
        local ranges = found[part.name]
        if ranges and part.closing and index > ends[part.name] then
            ends[part.name] = part.closing
            local length = parts[part.closing].at - part.after
            if part.name == "body" or length > SHORTEST_CONTENT then
                ranges[#ranges + 1] = { index, part.closing }
            end
        end
    end
    local only_article = #found.article == 1 and found.article[1] or nil
    local range = only_article or found.main[1] or found.article[1] or found.body[1] or { 1, #parts }
    return range[1], range[2]
end

local function fence_for(code, shortest)
    local longest = shortest - 1
    for run in code:gmatch("`+") do
        longest = math.max(longest, #run)
    end
    return string.rep("`", longest + 1)
end

local function inline_code(text)
    local code = collapse_ws(text)
    if code == "" then
        return ""
    end
    if code:find("`", 1, true) then
        local fence = fence_for(code, 2)
        return fence .. " " .. code .. " " .. fence
    end
    return "`" .. code .. "`"
end

local function link(html, part, label)
    local tag = html:sub(part.at, part.after - 1)
    local href = tag:match("%s[Hh][Rr][Ee][Ff]%s*=%s*\"([^\"]*)\"")
        or tag:match("%s[Hh][Rr][Ee][Ff]%s*=%s*'([^']*)'")
        or tag:match("%s[Hh][Rr][Ee][Ff]%s*=%s*([^%s\"'>]+)")
    href = href and trim(decode_entities(href)) or ""
    if label == "" then
        return href:match("^https?://") and href or ""
    end
    return href:match("^https?://") and "[" .. label .. "](" .. href .. ")" or label
end

local function tidy_lines(text)
    local lines = {}
    for line in (text .. "\n"):gmatch("([^\n]*)\n") do
        local normalized = collapse_ws(line)
        if normalized ~= "" or (#lines > 0 and lines[#lines] ~= "") then
            lines[#lines + 1] = normalized
        end
    end
    return trim(table.concat(lines, "\n"))
end

local function is_menu(parts, first, last)
    local index = first
    while index <= last do
        local part = parts[index]
        if part.text and part.text:match("%S") then
            return false
        end
        index = (part.name == "a" and part.closing or index) + 1
    end
    return true
end

local function html_to_markdown(html, parts)
    local code_blocks = {}
    local render

    local function inline(first, last)
        return collapse_ws(render(first, last, true))
    end

    local function code_block(first, last)
        local code = text_between(parts, first, last):gsub("^[ \t]*\r?\n", ""):gsub("%s+$", "")
        local fence = fence_for(code, 3)
        code_blocks[#code_blocks + 1] = fence .. "\n" .. code .. "\n" .. fence
        return "\n\n\0" .. #code_blocks .. "\0\n\n"
    end

    local function table_rows(first, last)
        local rows = {}
        local row
        local index = first
        while index <= last do
            local part = parts[index]
            local following = index + 1
            if part.name == "tr" and not part.is_closing then
                row = {}
                rows[#rows + 1] = row
            elseif (part.name == "td" or part.name == "th") and not part.is_closing then
                if not row then
                    row = {}
                    rows[#rows + 1] = row
                end
                while following <= last and not CELL_ENDS[parts[following].name] do
                    local inner = parts[following]
                    following = (inner.name == "table" and inner.closing or following) + 1
                end
                row[#row + 1] = inline(index + 1, math.min(following, last + 1) - 1):gsub("|", "\\|")
            elseif part.name == "table" and part.closing then
                following = part.closing + 1
            end
            index = following
        end
        return rows
    end

    local function is_layout(first, last)
        for index = first, last do
            if parts[index].name == "table" then
                return true
            end
        end
        return false
    end

    local function markdown_table(first, last)
        local lines = {}
        for _, row in ipairs(table_rows(first, last)) do
            if #row > 0 then
                lines[#lines + 1] = "| " .. table.concat(row, " | ") .. " |"
                if #lines == 1 then
                    lines[2] = "|" .. string.rep(" --- |", #row)
                end
            end
        end
        return "\n\n" .. table.concat(lines, "\n") .. "\n\n"
    end

    function render(first, last, is_inline)
        local out = {}
        local lists = {}
        local content_ends = first
        local header_ends = first
        local index = first

        local function is_after_list_mark()
            local before = out[#out] or ""
            return before == "- " or before:match("^%d+%. $") ~= nil
        end

        local function add_break(text)
            if not is_after_list_mark() then
                out[#out + 1] = text
            end
        end

        while index <= last do
            local part = parts[index]
            local name = part.name
            local closing = part.closing
            if closing and closing > last then
                closing = nil
            end
            local following = index + 1
            if part.text then
                local text = decode_entities(part.text)
                if text:match("%S") or (text ~= "" and not is_after_list_mark()) then
                    out[#out + 1] = (text:gsub("%s+", " "))
                end
            elseif part.is_closing then
                if name == "ul" or name == "ol" then
                    table.remove(lists)
                end
                if BLOCKS[name] then
                    add_break(name == "p" and "\n\n" or "\n")
                end
            elseif closing and SKIPPED[name] then
                following = closing + 1
            elseif closing and SKIPPED_OUTSIDE_THE_CONTENT[name] and index > content_ends then
                following = closing + 1
            elseif closing and name == "ul" and index < header_ends and is_menu(parts, index + 1, closing - 1) then
                following = closing + 1
            elseif closing and name:match("^h[1-6]$") then
                local heading = inline(index + 1, closing - 1)
                if heading ~= "" then
                    local mark = string.rep("#", tonumber(name:sub(2))) .. " "
                    out[#out + 1] = is_inline and " " .. heading .. " " or "\n\n" .. mark .. heading .. "\n\n"
                end
                following = closing + 1
            elseif closing and name == "pre" and not is_inline then
                out[#out + 1] = code_block(index + 1, closing - 1)
                following = closing + 1
            elseif closing and (name == "code" or name == "pre") then
                out[#out + 1] = inline_code(text_between(parts, index + 1, closing - 1))
                following = closing + 1
            elseif closing and name == "a" then
                out[#out + 1] = link(html, part, inline(index + 1, closing - 1))
                following = closing + 1
            elseif closing and MARKS[name] then
                local inner = render(index + 1, closing - 1, true)
                local text = trim(inner)
                if text ~= "" then
                    out[#out + 1] = (inner:match("^%s") and " " or "") .. MARKS[name] .. text .. MARKS[name]
                    out[#out + 1] = inner:match("%s$") and " " or nil
                end
                following = closing + 1
            elseif closing and name == "table" and not is_inline and not is_layout(index + 1, closing - 1) then
                out[#out + 1] = markdown_table(index + 1, closing - 1)
                following = closing + 1
            elseif name == "li" then
                local list = lists[#lists]
                out[#out + 1] = "\n"
                if list and list.is_ordered then
                    list.count = list.count + 1
                    out[#out + 1] = list.count .. ". "
                else
                    out[#out + 1] = "- "
                end
            elseif name == "br" then
                out[#out + 1] = "\n"
            elseif name == "hr" then
                out[#out + 1] = "\n\n---\n\n"
            elseif closing and name == "blockquote" and not is_inline then
                local quote = tidy_lines(render(index + 1, closing - 1))
                if quote ~= "" then
                    out[#out + 1] = "\n\n> " .. quote:gsub("\n", "\n> ") .. "\n\n"
                end
                following = closing + 1
            elseif BLOCKS[name] then
                if name == "ul" or name == "ol" then
                    lists[#lists + 1] = { is_ordered = name == "ol", count = 0 }
                end
                if (name == "article" or name == "main") and closing then
                    content_ends = math.max(content_ends, closing)
                elseif name == "header" and closing then
                    header_ends = math.max(header_ends, closing)
                end
                add_break(name == "p" and "\n\n" or "\n")
            end
            index = following
        end
        return table.concat(out)
    end

    local text = tidy_lines(render(content_range(parts)))
    return (text:gsub("([> ]*)\0(%d+)\0", function(quotes, number)
        return quotes .. code_blocks[tonumber(number)]:gsub("\n", "\n" .. quotes)
    end))
end

local function resolve_max_bytes(requested)
    return math.floor(math.max(1024, tonumber(requested) or tonumber(get_config("max_bytes")) or 16777216))
end

local function truncate_utf8(text, limit)
    if #text <= limit then
        return text, false
    end
    local cut = limit
    while cut > 0 and limit - cut < 3 do
        local next_byte = text:byte(cut + 1)
        if not next_byte or next_byte < 0x80 or next_byte >= 0xC0 then
            break
        end
        cut = cut - 1
    end
    return text:sub(1, cut), true
end

local function resolve_timeout()
    return math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 60))
end

local function page_of(title, text)
    if type(text) ~= "string" or text:match("^%s*$") then
        error("the page has no text")
    end
    return { title = type(title) == "string" and title:match("^%s*(.-)%s*$") or nil, text = text }
end

local function page_from_parallel(url)
    local answer = json.decode(call(get_config("parallel_url"), "web_fetch", {
        urls = { url },
        full_content = true,
    }))
    local page = type(answer.results) == "table" and answer.results[1] or {}
    local excerpts = type(page.excerpts) == "table" and table.concat(page.excerpts, "\n") or nil
    local whole = type(page.full_content) == "string" and page.full_content:match("%S") and page.full_content
    return page_of(page.title, whole or excerpts)
end

local function page_from_exa(url)
    local text = call(get_config("exa_url"), "web_fetch_exa", { urls = { url }, maxCharacters = 40000 })
    local title, content = text:match("^# ([^\n]*)\nURL: [^\n]*\n(.*)$")
    if not content and text:match("^%s*Error") then
        error(text:sub(1, 300))
    end
    return page_of(title, content or text)
end

local function page_from_jina(url)
    local base_url = tostring(get_config("jina_url")):gsub("/+$", "")
    local response = fetch(base_url .. "/" .. url, {
        headers = { ["User-Agent"] = "lh", ["Accept"] = "application/json" },
        timeout_seconds = seconds_to_wait(),
    })
    local status = tonumber(response.status) or 0
    local body = tostring(response.body or "")
    if status < 200 or status >= 300 then
        error("HTTP " .. status .. ": " .. body:sub(1, 300))
    end
    local page = json.decode(body).data or {}
    return page_of(page.title, page.content)
end

local CONNECTION_FAILURES = { "fetch transport error", "fetch read error", "nothing arrived for" }
local REFUSED_TO_PROGRAMS = { [403] = true, [405] = true, [406] = true, [429] = true }
local PRIVATE_NAMES = names("local localhost internal intranet lan home corp test arpa")
local SECRETS_IN_ADDRESSES = { "token", "key", "secret", "signature", "sig", "password", "passwd", "auth", "session", "code" }
local SHORTEST_PAGE = 200

local function carries_a_secret(url)
    for name in (url:match("[?#](.*)") or ""):lower():gmatch("([^&;=?#]+)=") do
        for word in name:gmatch("%a+") do
            for _, secret in ipairs(SECRETS_IN_ADDRESSES) do
                if word == secret or (#secret > 4 and word:find(secret, 1, true)) then
                    return true
                end
            end
        end
    end
    return false
end

local function is_public(url)
    local host = url:lower():match("^https?://([^/?#]*)")
    if not host or host:find("[@%[%%]") or carries_a_secret(url) then
        return false
    end
    host = host:gsub(":%d*$", ""):gsub("%.$", "")
    local first, second = host:match("^(%d+)%.(%d+)%.%d+%.%d+$")
    if first and not ("." .. host):find("%.0%d") then
        first, second = tonumber(first), tonumber(second)
        return not (
            first == 0
            or first == 10
            or first == 127
            or first >= 224
            or (first == 100 and second >= 64 and second <= 127)
            or (first == 169 and second == 254)
            or (first == 172 and second >= 16 and second <= 31)
            or (first == 192 and second == 168)
        )
    end
    local ending = host:match("%.([%w-]+)$")
    return ending ~= nil and ending:find("^%a") ~= nil and not PRIVATE_NAMES[ending]
end

local function read_online(url, reason, max_bytes)
    local limit = resolve_max_bytes(max_bytes)
    local backend, page = first_answer({
        { name = "Parallel", ask = page_from_parallel },
        { name = "Exa", ask = page_from_exa },
        { name = "Jina", ask = page_from_jina },
    }, url)
    local text, truncated = truncate_utf8(page.text, limit)
    local note = "read through " .. backend .. ", because " .. reason
    if truncated then
        note = note .. "; only the first " .. #text .. " of " .. #page.text .. " bytes were returned"
    end
    return {
        final_url = url,
        backend = backend,
        title = page.title,
        complete = not truncated,
        text = text,
        note = note,
    }
end

local function connection_failure(message)
    for _, failure in ipairs(CONNECTION_FAILURES) do
        local start = message:find(failure, 1, true)
        if start then
            return message:sub(start):match("[^\n]*")
        end
    end
    return nil
end

local function reason_to_read_online(page, html)
    if REFUSED_TO_PROGRAMS[page.status] or page.status >= 500 then
        return "the site answered with HTTP " .. page.status
    end
    if page.content_type:lower():find("application/pdf", 1, true) then
        return "it is a PDF file"
    end
    if html and html:lower():find("<script", 1, true) and #page.text < SHORTEST_PAGE then
        return "it shows its text only with JavaScript"
    end
    return nil
end

local function read_page(url, max_bytes)
    local user_agent = get_config("user_agent")
    if type(user_agent) ~= "string" or user_agent == "" then
        user_agent = "lh/0.7"
    end

    local response = fetch(url, {
        method = "GET",
        headers = {
            ["User-Agent"] = user_agent,
            ["Accept"] = "text/markdown, text/html, text/plain, application/json;q=0.9, */*;q=0.5",
        },
        max_bytes = resolve_max_bytes(max_bytes),
        timeout_seconds = resolve_timeout(),
    })

    local content_type = tostring(response.content_type or "application/octet-stream")
    local raw_body = tostring(response.body or "")
    local is_html = content_type:lower():find("html", 1, true) ~= nil
    local title = nil
    local text = raw_body
    if is_html then
        local html = raw_body:gsub("%z", "")
        local parts = read_parts(html)
        title = extract_title(parts)
        if tostring(get_config("extract_markdown")) ~= "false" then
            text = html_to_markdown(html, parts)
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
    if response.truncated then
        result.note = "only the first " .. #raw_body .. " bytes of the page were read; the whole page is in output_file"
        result.output_file = response.output_file
    end
    return result, is_html and raw_body or nil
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
            description = "Optional number of response bytes to read; the rest is only saved to a file",
        },
    },
    required = { "url" },
    additionalProperties = false,
}

register_tool(
    "web_fetch",
    "Read a web page, document or PDF file at an http:// or https:// URL and return its text as markdown.",
    schema,
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or url:match("^%s*$") then
            error("web_fetch requires a non-empty url string")
        end

        url = trim(url)
        local answered, page, html = pcall(read_page, url, args.max_bytes)
        if not answered then
            local failure = connection_failure(tostring(page))
            if not failure or not is_public(url) then
                error(page, 0)
            end
            return read_online(url, failure, args.max_bytes)
        end
        local reason = is_public(url) and reason_to_read_online(page, html)
        if reason then
            local is_read, online = pcall(read_online, url, reason, args.max_bytes)
            if is_read and (page.status ~= 200 or not html or #online.text > #page.text) then
                return online
            end
        end
        return page
    end,
    "web_fetch"
)
