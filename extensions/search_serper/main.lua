register_keyed_search({
    tool = "serper_search",
    name = "Serper",
    path = "/search",
    key_header = "X-API-KEY",
    most_results = 100,
    question = function(query, limit)
        return { q = query, num = limit }
    end,
    found = function(answer)
        return answer.organic or {}
    end,
    result = function(found)
        return { title = found.title, url = found.link, snippet = found.snippet, published_at = found.date }
    end,
})
