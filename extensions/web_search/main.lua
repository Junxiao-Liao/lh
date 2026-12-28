local most_results = 10
local longest_snippet = 1500

local function shortened(text)
    if #text <= longest_snippet then
        return text
    end
    local last = longest_snippet
    while last > 0 and (text:byte(last + 1) or 0) & 0xC0 == 0x80 do
        last = last - 1
    end
    return text:sub(1, last) .. "…"
end

local function from_parallel(query)
    local answer = json.decode(call(get_config("parallel_url"), "web_search", {
        objective = query,
        search_queries = { query },
    }))
    local results = {}
    for _, found in ipairs(answer.results) do
        results[#results + 1] = {
            title = type(found.title) == "string" and found.title or found.url,
            url = found.url,
            snippet = shortened(table.concat(found.excerpts or {}, "\n")),
            published_at = type(found.publish_date) == "string" and found.publish_date or nil,
        }
    end
    return results
end

local function from_exa(query, limit)
    local text = call(get_config("exa_url"), "web_search_exa", {
        query = query,
        objective = query,
        numResults = limit,
    })
    local results = {}
    local rest = "\n" .. text
    local start = rest:find("\nTitle: ", 1, true)
    while start do
        local following = rest:find("\nTitle: [^\n]*\nURL: ", start + 1)
        local entry = rest:sub(start + 1, (following or 0) - 1)
        local title, url = entry:match("^Title: ([^\n]*)\nURL: (%S+)")
        if url then
            local published = entry:match("\nPublished: (%d[^\n]*)")
            local highlights = entry:match("\nHighlights:\n(.*)") or ""
            results[#results + 1] = {
                title = title,
                url = url,
                snippet = shortened((highlights:gsub("%s+$", ""))),
                published_at = published,
            }
        end
        start = following
    end
    if #results == 0 and text:find("URL: ", 1, true) then
        error("an answer in an unknown form")
    end
    return results
end

register_tool(
    "web_search",
    "Search the web and return ranked results (title, URL, snippet).",
    {
        type = "object",
        properties = {
            query = {
                type = "string",
                description = "Search query string",
            },
            limit = {
                type = "integer",
                description = "Maximum number of results to return (1..10)",
            },
        },
        required = { "query" },
        additionalProperties = false,
    },
    function(args)
        local query = type(args) == "table" and args.query or nil
        if type(query) ~= "string" or query:match("^%s*$") then
            error("web_search requires a non-empty query string")
        end
        local asked = math.floor(math.max(1, tonumber(args.limit) or tonumber(get_config("default_limit")) or 8))
        local limit = math.min(asked, most_results)
        local backend, results = first_answer({
            { name = "Parallel", ask = from_parallel },
            { name = "Exa", ask = from_exa },
        }, query, limit)
        local kept = {}
        for index = 1, math.min(limit, #results) do
            kept[index] = results[index]
        end
        return {
            backend = backend,
            results = kept,
            note = asked > limit and "at most " .. most_results .. " results can be asked for" or nil,
        }
    end,
    "web_search"
)
