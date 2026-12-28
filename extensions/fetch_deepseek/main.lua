register_tool(
    "deepseek_fetch",
    "Read a web page with DeepSeek and return its content as markdown.",
    {
        type = "object",
        properties = {
            url = { type = "string", description = "The http:// or https:// URL to read" },
        },
        required = { "url" },
        additionalProperties = false,
    },
    function(args)
        local url = type(args) == "table" and args.url or nil
        if type(url) ~= "string" or not url:match("^https?://") then
            error("deepseek_fetch requires an http:// or https:// url string")
        end
        local base_url = tostring(get_config("base_url")):gsub("/+$", "")
        local response = fetch(base_url .. "/v1/tools/fetch", {
            method = "POST",
            headers = {
                ["User-Agent"] = "lh",
                ["Content-Type"] = "application/json",
                ["Accept"] = "application/json",
                ["Authorization"] = "Bearer {{secret:api_key}}",
            },
            body = json.encode({ url = url }),
            timeout_seconds = math.floor(math.max(1, tonumber(get_config("timeout_secs")) or 60)),
        })
        local status = tonumber(response.status) or 0
        local body = tostring(response.body or "")
        if status < 200 or status >= 300 then
            error("DeepSeek could not read the page (HTTP " .. status .. "): " .. body:sub(1, 500))
        end
        if response.truncated then
            error("the DeepSeek reply is too large; it is saved in " .. tostring(response.output_file))
        end
        local page = json.decode(body)
        return {
            final_url = url,
            backend = "DeepSeek",
            title = type(page.title) == "string" and page.title or nil,
            text = tostring(page.content or ""),
        }
    end,
    "web_fetch"
)
