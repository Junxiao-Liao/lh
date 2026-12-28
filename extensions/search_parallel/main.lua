register_keyed_search({
    tool = "parallel_search",
    name = "Parallel",
    path = "/v1/search",
    key_header = "x-api-key",
    most_results = 20,
    question = function(query, limit)
        return { objective = query, search_queries = { query }, mode = "fast", advanced_settings = { max_results = limit } }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.excerpts, published_at = found.publish_date }
    end,
})
