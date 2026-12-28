register_keyed_search({
    tool = "perplexity_search",
    name = "Perplexity",
    path = "/search",
    key_header = "Authorization",
    before_key = "Bearer ",
    most_results = 20,
    question = function(query, limit)
        return { query = query, max_results = limit }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.snippet, published_at = found.date }
    end,
})
