register_keyed_search({
    tool = "deepseek_search",
    name = "DeepSeek",
    path = "/v1/tools/search",
    key_header = "Authorization",
    before_key = "Bearer ",
    most_results = 50,
    question = function(query, limit)
        return { query = query, count = limit }
    end,
    found = function(answer)
        return answer.results or {}
    end,
    result = function(found)
        local text = text_or_nil(found.summary) or found.snippet
        return { title = found.title, url = found.url, snippet = text, published_at = found.date }
    end,
})
