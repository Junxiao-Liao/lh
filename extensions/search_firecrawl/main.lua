register_keyed_search({
    tool = "firecrawl_search",
    name = "Firecrawl",
    path = "/v2/search",
    key_header = "Authorization",
    before_key = "Bearer ",
    most_results = 100,
    question = function(query, limit)
        return { query = query, limit = limit }
    end,
    found = function(answer)
        return type(answer.data) == "table" and answer.data.web or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.description }
    end,
})
