register_keyed_search({
    tool = "you_search",
    name = "You.com",
    path = "/v1/search",
    key_header = "X-API-Key",
    most_results = 100,
    question = function(query, limit)
        return { query = query, count = limit }
    end,
    found = function(answer)
        return type(answer.results) == "table" and answer.results.web or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.snippets or found.description, published_at = found.page_age }
    end,
})
