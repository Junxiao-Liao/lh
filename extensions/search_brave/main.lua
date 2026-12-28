register_keyed_search({
    tool = "brave_search",
    name = "Brave Search",
    path = "/res/v1/web/search",
    key_header = "X-Subscription-Token",
    most_results = 20,
    question = function(query, limit)
        return { q = query, count = limit, text_decorations = false }
    end,
    found = function(answer)
        return type(answer.web) == "table" and answer.web.results or {}
    end,
    result = function(found)
        return { title = found.title, url = found.url, snippet = found.description, published_at = found.page_age }
    end,
})
