register_keyed_search({
    tool = "linkup_search",
    name = "Linkup",
    path = "/v1/search",
    key_header = "Authorization",
    before_key = "Bearer ",
    most_results = 20,
    question = function(query, limit)
        return { q = query, depth = "standard", outputType = "searchResults", maxResults = limit }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        return { title = found.name, url = found.url, snippet = found.content, published_at = found.publishedAt }
    end,
})
