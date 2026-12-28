register_keyed_search({
    tool = "exa_search",
    name = "Exa",
    path = "/search",
    key_header = "x-api-key",
    most_results = 100,
    question = function(query, limit)
        return { query = query, numResults = limit, contents = { highlights = true } }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.highlights, published_at = found.publishedDate }
    end,
})
