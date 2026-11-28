local function parse_json(str)
    local pos = 1
    local len = #str

    local function skip_ws()
        local _, next_pos = str:find("^[ \t\r\n]*", pos)
        if next_pos then
            pos = next_pos + 1
        end
    end

    local parse_value

    local function parse_string()
        pos = pos + 1
        local parts = {}
        while pos <= len do
            local ch = str:sub(pos, pos)
            if ch == '"' then
                pos = pos + 1
                return table.concat(parts)
            elseif ch == "\\" then
                pos = pos + 1
                local esc = str:sub(pos, pos)
                if esc == '"' or esc == "\\" or esc == "/" then
                    parts[#parts + 1] = esc
                    pos = pos + 1
                elseif esc == "b" then
                    parts[#parts + 1] = "\b"
                    pos = pos + 1
                elseif esc == "f" then
                    parts[#parts + 1] = "\f"
                    pos = pos + 1
                elseif esc == "n" then
                    parts[#parts + 1] = "\n"
                    pos = pos + 1
                elseif esc == "r" then
                    parts[#parts + 1] = "\r"
                    pos = pos + 1
                elseif esc == "t" then
                    parts[#parts + 1] = "\t"
                    pos = pos + 1
                elseif esc == "u" then
                    local hex = str:sub(pos + 1, pos + 4)
                    local code = tonumber(hex, 16)
                    pos = pos + 5
                    if code then
                        local ok, ch_utf8 = pcall(utf8.char, code)
                        if ok then
                            parts[#parts + 1] = ch_utf8
                        end
                    end
                else
                    error("invalid escape sequence in JSON")
                end
            else
                local next_special = str:find('["\\]', pos)
                if not next_special then
                    error("unterminated JSON string")
                end
                parts[#parts + 1] = str:sub(pos, next_special - 1)
                pos = next_special
            end
        end
        error("unterminated JSON string")
    end

    local function parse_array()
        pos = pos + 1
        local arr = {}
        skip_ws()
        if str:sub(pos, pos) == "]" then
            pos = pos + 1
            return arr
        end
        while true do
            skip_ws()
            arr[#arr + 1] = parse_value()
            skip_ws()
            local ch = str:sub(pos, pos)
            if ch == "]" then
                pos = pos + 1
                return arr
            elseif ch == "," then
                pos = pos + 1
            else
                error("expected ',' or ']' in JSON array")
            end
        end
    end

    local function parse_object()
        pos = pos + 1
        local obj = {}
        skip_ws()
        if str:sub(pos, pos) == "}" then
            pos = pos + 1
            return obj
        end
        while true do
            skip_ws()
            if str:sub(pos, pos) ~= '"' then
                error("expected string key in JSON object")
            end
            local key = parse_string()
            skip_ws()
            if str:sub(pos, pos) ~= ":" then
                error("expected ':' in JSON object")
            end
            pos = pos + 1
            skip_ws()
            obj[key] = parse_value()
            skip_ws()
            local ch = str:sub(pos, pos)
            if ch == "}" then
                pos = pos + 1
                return obj
            elseif ch == "," then
                pos = pos + 1
            else
                error("expected ',' or '}' in JSON object")
            end
        end
    end

    parse_value = function()
        skip_ws()
        local ch = str:sub(pos, pos)
        if ch == '"' then
            return parse_string()
        elseif ch == "{" then
            return parse_object()
        elseif ch == "[" then
            return parse_array()
        elseif str:sub(pos, pos + 3) == "true" then
            pos = pos + 4
            return true
        elseif str:sub(pos, pos + 4) == "false" then
            pos = pos + 5
            return false
        elseif str:sub(pos, pos + 3) == "null" then
            pos = pos + 4
            return nil
        else
            local num = str:match("^%-?%d+%.?%d*[eE]?[+-]?%d*", pos)
            if num and num ~= "" then
                pos = pos + #num
                return tonumber(num)
            end
            error("unexpected token in JSON at position " .. tostring(pos))
        end
    end

    return parse_value()
end

register_catalog_reader("gemini-list", function(body)
    local decoded = parse_json(tostring(body or "{}"))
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
