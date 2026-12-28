register_keyed_search({
    tool = "tavily_search",
    name = "Tavily",
    path = "/search",
    key_header = "Authorization",
    before_key = "Bearer ",
    most_results = 20,
    question = function(query, limit)
        return { query = query, max_results = limit, include_published_date = true }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.content, published_at = found.published_date }
    end,
})
