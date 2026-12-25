register_catalog_reader("gemini-list", function(body)
    local decoded = json.decode(tostring(body or "{}"))
    local models = type(decoded) == "table" and type(decoded.models) == "table" and decoded.models or {}
    local entries = {}
    for _, item in ipairs(models) do
        if type(item) == "table" and type(item.name) == "string" and item.name ~= "" then
            local id = item.name:gsub("^models/", "")
            local entry = {
                id = id,
                input_image = true,
            }
            if type(item.displayName) == "string" and item.displayName ~= "" then
                entry.display_name = item.displayName
            end
            if type(item.inputTokenLimit) == "number" and item.inputTokenLimit > 0 then
                entry.context_window = math.floor(item.inputTokenLimit)
            end
            if type(item.outputTokenLimit) == "number" and item.outputTokenLimit > 0 then
                entry.output_limit = math.floor(item.outputTokenLimit)
            end
            entries[#entries + 1] = entry
        end
    end
    return entries
end)
