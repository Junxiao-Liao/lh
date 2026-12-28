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
    return page_of(page.title, type(page.full_content) == "string" and page.full_content or excerpts)
end

local function page_from_exa(url)
    local text = call(get_config("exa_url"), "web_fetch_exa", { urls = { url }, maxCharacters = 40000 })
    local title, content = text:match("^# ([^\n]*)\nURL: [^\n]*\n(.*)$")
    return page_of(title, content)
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

register_tool(
    "web_read",
    "Read a public web page through an online reader and return its text. It also reads PDF files and pages that need JavaScript or that web_fetch cannot read.",
    {
        type = "object",
        properties = {
            url = { type = "string", description = "The http:// or https:// URL to read" },
        },
        required = { "url" },
        additionalProperties = false,
    },
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://%S+$") then
            error("web_read requires an http:// or https:// url string")
        end
        local backend, page = first_answer({
            { name = "Parallel", ask = page_from_parallel },
            { name = "Exa", ask = page_from_exa },
            { name = "Jina", ask = page_from_jina },
        }, url)
        return { final_url = url, backend = backend, title = page.title, text = page.text }
    end,
    "web_fetch"
)
